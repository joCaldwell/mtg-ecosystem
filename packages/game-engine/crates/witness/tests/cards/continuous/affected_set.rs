//! The set a resolved continuous effect affects (CAP-7 PR 6). It is fixed
//! when the effect begins: the battlefield incarnations it names then,
//! without phased-out ones (CR 611.2c, 702.26b). A later "them" in the same
//! sequence reads that set (CR 608.2c), and "they each get" reads the
//! announced group's members that are still legal (CR 608.2b). A captured
//! object that leaves is a new object the effect never affects (CR 400.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Creatures you control get +1/+1 until end of turn. Untap them."
const RALLYING_ROAR: &str = fixture!("40ee79dd-cf53-415c-8e3c-d1a125a735db");
/// "Untap up to two target creatures. They each get +2/+2 until end of turn."
const SYNCHRONIZED_STRIKE: &str = fixture!("59d9070c-dc60-420e-aa0e-32cfb97dfe88");
/// "Gain control of all artifacts your opponents control until end of turn.
/// Untap them. They gain haste until end of turn."
const BROADCAST_TAKEOVER: &str = fixture!("e0d221da-16cd-4399-830f-eecc9a0912eb");

fn pt(g: &Game, object: ObjectId) -> (Quantity, Quantity) {
    let c = g.characteristics(object).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

/// The captured sets of the resolved continuous effects, each sorted.
fn captured(g: &Game) -> Vec<Vec<ObjectId>> {
    g.state
        .rules
        .effects
        .iter()
        .filter_map(|e| match &e.kind {
            ResolvedEffectKind::Continuous { targets, .. } => {
                let mut targets = targets.clone();
                targets.sort();
                Some(targets)
            }
            _ => None,
        })
        .collect()
}

/// Four players. Seat 0 attacks with one Grizzly Bears, so it is tapped,
/// and keeps the other home. Rallying Roar captures both (CR 611.2c), and
/// "untap them" untaps that set (CR 608.2c). Seat 1's creature is not in it.
#[test]
fn rallying_roar_untaps_the_creatures_it_pumped() {
    let mut g = with(
        board(&[RALLYING_ROAR]),
        &[
            ("Rallying Roar", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 1, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let [attacker, home, theirs] = [1, 2, 3].map(|id| object(&g, id));
    let r = attackers(&mut g);
    g.respond(r.player, r.id, r.attack(vec![(attacker, PlayerId(1))]))
        .unwrap();
    Driver::request(&mut g, u64::MAX);
    assert!(g.current(attacker).unwrap().tapped);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6]);
    settle(&mut g, &[]);
    for bear in [attacker, home] {
        assert!(!g.current(bear).unwrap().tapped);
        assert_eq!(pt(&g, bear), (3.into(), 3.into()));
    }
    assert_eq!(pt(&g, theirs), (2.into(), 2.into()));
    let mut ours = vec![attacker, home];
    ours.sort();
    assert_eq!(captured(&g), vec![ours]);
}

/// One of Synchronized Strike's two targets is returned to its owner's
/// hand in response. The legal one untaps and gets +2/+2 (CR 608.2b).
#[test]
fn synchronized_strike_affects_its_still_legal_target() {
    let mut g = with(
        board(&[SYNCHRONIZED_STRIKE]),
        &[
            ("Synchronized Strike", 0, true),
            ("Unsummon", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
        ],
    );
    let [kept, bounced] = [2, 3].map(|id| object(&g, id));
    let r = attackers(&mut g);
    let attack = r.attack(vec![(kept, PlayerId(1)), (bounced, PlayerId(1))]);
    g.respond(r.player, r.id, attack).unwrap();
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    let Shape::Pick { slots, .. } = &r.shape else {
        panic!("expected target pick: {r:?}");
    };
    let mut rows = [kept, bounced]
        .map(|object| r.index(&Candidate::Object { object }).unwrap())
        .into_iter();
    let picks = slots
        .iter()
        .map(|slot| rows.by_ref().take(slot.max as usize).collect())
        .collect();
    g.respond(r.player, r.id, Answer::Pick { picks }).unwrap();
    Driver::pay(&mut g, &[4, 5, 6]);
    Driver::cast(&mut g, CardId(1));
    Driver::pick_object(&mut g, bounced);
    Driver::pay(&mut g, &[7]);
    settle(&mut g, &[]);
    assert!(!g.current(kept).unwrap().tapped);
    assert_eq!(pt(&g, kept), (4.into(), 4.into()));
    assert_eq!(
        g.zone(object(&g, 3)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(captured(&g), vec![vec![kept]]);
}

/// Seat 1 attacks with Darksteel Myr, which stays tapped into seat 0's
/// turn. Broadcast Takeover steals it, untaps it and gives it haste, so it
/// attacks this turn although seat 0 has not controlled it continuously
/// since the turn began (CR 302.6, 702.10b). Seat 1's Grizzly Bears is not
/// an artifact, so it is not in the set; seat 1's Sol Ring, a noncreature
/// artifact, is.
#[test]
fn broadcast_takeover_gives_the_stolen_artifacts_haste() {
    let mut g = with(
        board(&[BROADCAST_TAKEOVER]),
        &[
            ("Broadcast Takeover", 0, true),
            ("Darksteel Myr", 1, false),
            ("Grizzly Bears", 1, false),
            ("Sol Ring", 1, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let [myr, bears, ring] = [1, 2, 3].map(|id| object(&g, id));
    let turn = g.state.rules.turn.number;
    loop {
        let d = Driver::request(&mut g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > turn
            && rules.active == Some(PlayerId(0))
            && rules.turn.step == TurnStep::PrecombatMain
            && rules.stack.is_empty()
        {
            break;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers if d.player == PlayerId(1) => d.attack(vec![(myr, PlayerId(0))]),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            ref other => panic!("{other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert!(g.current(myr).unwrap().tapped);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6, 7, 8]);
    settle(&mut g, &[]);
    let stolen = g.current(myr).unwrap();
    assert_eq!(stolen.controller, PlayerId(0));
    assert!(!stolen.tapped);
    assert!(keywords(&g, myr).contains(&KeywordAbility::Haste));
    assert_eq!(g.current(bears).unwrap().controller, PlayerId(1));
    assert!(!keywords(&g, bears).contains(&KeywordAbility::Haste));
    // A noncreature artifact is in the set too: stolen, with haste.
    assert_eq!(g.current(ring).unwrap().controller, PlayerId(0));
    assert!(
        !g.characteristics(ring)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert!(keywords(&g, ring).contains(&KeywordAbility::Haste));
    // The haste grant over step 0's captured set restores, proved by the
    // control change that captured it.
    let snapshot = g.snapshot().unwrap();
    let restored = restore_snapshot(&g, &snapshot);
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    // A grant naming an object the control change did not capture, with
    // the object's own stored handles, is refused only by the sibling
    // proof at restore.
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
    let grant = forged
        .state
        .rules
        .effects
        .iter_mut()
        .filter(|e| {
            matches!(&e.kind, ResolvedEffectKind::Continuous { targets, .. } if targets.contains(&myr))
        })
        .max_by_key(|e| e.id)
        .unwrap();
    let ResolvedEffectKind::Continuous { targets, .. } = &mut grant.kind else {
        unreachable!()
    };
    let at = targets.partition_point(|t| *t < bears);
    targets.insert(at, bears);
    grant.target_handles.splice(at * 4..at * 4, handles);
    let refused = forged
        .snapshot()
        .and_then(|snapshot| Game::restore(g.prepared.as_ref().clone(), &snapshot).map(drop))
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "effect definition/provenance invariant"
    );
    let r = attackers(&mut g);
    assert!(r.index(&Candidate::Object { object: myr }).is_some());
    assert!(r.index(&Candidate::Object { object: bears }).is_none());
}
