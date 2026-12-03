//! The set a resolved continuous effect affects (CAP-7 PR 6). It is fixed
//! when the effect begins: the battlefield incarnations it names then,
//! without phased-out ones (CR 611.2c, 702.26b). A later "them" in the same
//! sequence reads that set (CR 608.2c), and "they each get" reads the
//! announced group's members that are still legal (CR 608.2b). A captured
//! object that leaves is a new object the effect never affects (CR 400.7).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
/// "Creatures you control get +1/+3 until end of turn. Untap them."
const RALLY_TO_BATTLE: &str = fixture!("9d8d88dd-c266-4b7d-a756-ac2d8976ca89");
/// "Untap up to two target creatures. They each get +2/+2 until end of turn."
const SYNCHRONIZED_STRIKE: &str = fixture!("59d9070c-dc60-420e-aa0e-32cfb97dfe88");
/// The same text as Synchronized Strike.
const JOIN_FORCES: &str = fixture!("6f8bf849-890e-4fc7-981f-37ff4b4fb844");
/// "Whenever a creature you control attacks, it gets +2/+2 until end of turn."
const FERVENT_CHARGE: &str = fixture!("6226db2b-d1a8-4c41-b802-67d3f65d2ca3");
/// "Gain control of all artifacts your opponents control until end of turn.
/// Untap them. They gain haste until end of turn."
const BROADCAST_TAKEOVER: &str = fixture!("e0d221da-16cd-4399-830f-eecc9a0912eb");
/// Both modes: "Gain control of all creatures with power 4 or greater [3 or
/// less] until end of turn. Untap those creatures. They gain haste until end
/// of turn."
const MOB_RULE: &str = fixture!("acca2128-6ebb-48a5-a6a2-1bc5e4aa86ce");
/// Tibalt, the Fiend-Blooded's −6: "Gain control of all creatures until end
/// of turn. Untap them. They gain haste until end of turn."
const TIBALT: &str = fixture!("ee9c57c6-41ef-4328-8417-e5a433eadf17");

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

/// Paths where two JSON values differ.
fn differences(a: &serde_json::Value, b: &serde_json::Value, path: String, out: &mut Vec<String>) {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => differences(v, w, format!("{path}/{k}"), out),
                    None => out.push(format!("{path}/{k}")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                differences(v, w, format!("{path}/{i}"), out);
            }
        }
        _ if a == b => {}
        _ => out.push(path),
    }
}

fn spell(raw: &str) -> serde_json::Value {
    serde_json::to_value(lowered(raw).spell.unwrap()).unwrap()
}

/// Rally to Battle lowers through Rallying Roar's rows: its spell differs
/// only in the toughness amount. Join Forces lowers as Synchronized Strike.
#[test]
fn affected_set_consumers_lower_through_the_same_rows() {
    let mut out = Vec::new();
    differences(
        &spell(RALLYING_ROAR),
        &spell(RALLY_TO_BATTLE),
        String::new(),
        &mut out,
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].contains("/toughness/"), "{out:?}");
    assert_eq!(spell(SYNCHRONIZED_STRIKE), spell(JOIN_FORCES));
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

/// A phased-out creature is treated as though it does not exist (CR
/// 702.26b), so Rallying Roar neither pumps nor untaps it. Phasing is
/// forged (no admitted card phases a permanent out), so this game is
/// checked by validation, not replay.
#[test]
fn rallying_roar_skips_a_phased_out_creature() {
    let mut g = with(
        board(&[RALLYING_ROAR]),
        &[
            ("Rallying Roar", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let [present, phased] = [1, 2].map(|id| object(&g, id));
    g.state.rules.objects.get_mut(&CardId(2)).unwrap().tapped = true;
    g.phase_out_permanents(phasing::PhaseSelection::Target(phased))
        .unwrap();
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5]);
    while !g.state.rules.stack.is_empty() {
        Driver::pass(&mut g);
        Driver::request(&mut g, u64::MAX);
    }
    assert_eq!(captured(&g), vec![vec![present]]);
    assert_eq!(pt(&g, present), (3.into(), 3.into()));
    let phased = g.current(phased).unwrap();
    assert!(phased.tapped && !phased.present_on_battlefield());
    g.validate_state().unwrap();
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

/// After Rallying Roar, one pumped creature returns to its owner's hand.
/// In the owner's and an opponent's views, that captured object has no
/// current handle, and neither view shows the hand card's handle; the
/// other captured object is unchanged. A restored game keeps the nested
/// capture, and the effect ends at cleanup (CR 400.7, 514.2, 611.2c).
#[test]
fn a_captured_object_that_leaves_is_shown_as_left() {
    let mut g = with(
        board(&[RALLYING_ROAR]),
        &[
            ("Rallying Roar", 0, true),
            ("Unsummon", 0, true),
            ("Grizzly Bears", 0, false),
            ("Grizzly Bears", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Island", 0, false),
        ],
    );
    let [bounced, kept] = [2, 3].map(|id| object(&g, id));
    cast_on(&mut g, 0, &[], &[4, 5, 6]);

    let snapshot = g.snapshot().unwrap();
    let mut restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_eq!(captured(&restored), captured(&g));
    next_turn(&mut restored);
    assert!(captured(&restored).is_empty());
    assert_eq!(pt(&restored, kept), (2.into(), 2.into()));

    cast_on(&mut g, 1, &[target(bounced)], &[7]);
    let in_hand = g.current(object(&g, 2)).unwrap().clone();
    assert_eq!(in_hand.zone, Zone::Hand { owner: PlayerId(0) });
    for viewer in [PlayerId(0), PlayerId(1)] {
        let kept_handle = g
            .visible_object(viewer, g.current(kept).unwrap())
            .unwrap()
            .unwrap()
            .handle;
        let hand_handle = g
            .visible_object(viewer, &in_hand)
            .unwrap()
            .map(|o| o.handle);
        let effects = g.visible_effects(viewer).unwrap();
        let [VisibleEffect::Continuous { targets, .. }] = effects.as_slice() else {
            panic!("expected Rallying Roar's effect: {effects:?}");
        };
        assert_eq!(targets.len(), 2);
        assert_eq!(targets.iter().filter(|t| t.current.is_none()).count(), 1);
        assert!(
            targets
                .iter()
                .any(|t| t.current == Some(kept_handle.clone()))
        );
        if let Some(hand) = hand_handle {
            assert!(
                targets
                    .iter()
                    .all(|t| t.announced != hand && t.current.as_ref() != Some(&hand))
            );
        }
    }
    assert_eq!(pt(&g, kept), (3.into(), 3.into()));
}

/// CR 400.7, 611.2c: an event object that names an incarnation not on the
/// battlefield is no set a continuous effect can capture, so a pump of the
/// creature that died rejects at its located code. The attack role, a
/// battlefield incarnation, stays admitted.
#[test]
fn a_continuous_effect_on_an_off_battlefield_event_object_rejects() {
    let fervent = lowered(FERVENT_CHARGE);
    assert!(fervent.validate().is_ok());
    // "Whenever a creature you control dies, it gets +2/+2 until end of turn."
    let mut value = serde_json::to_value(&fervent).unwrap();
    let trigger = &mut value["triggered"][0];
    let pattern = &mut trigger["condition"]["event"]["pattern"];
    let filter = pattern["attacker"].take();
    *pattern = serde_json::json!({ "event": "dies", "object": filter });
    let what = &mut trigger["program"]["instructions"][0]["node"]["do"]["what"];
    assert_eq!(what["object"]["role"], "attacked");
    what["object"]["role"] = "died".into();
    let died: Definition = serde_json::from_value(value).unwrap();
    // The capability closure would also refuse the edit, so this reads the
    // checker directly.
    let error = definition_tiers(&died).unwrap_err().to_string();
    assert!(error.contains("continuous event object zone"), "{error}");
}

/// CR 611.2c, 608.2c: "they gain haste" reads the set the control change
/// captured, as "untap them" does, so a second reader joins the same
/// sequence. Mob Rule and Tibalt lower through the same rows.
#[test]
fn a_second_reader_of_a_captured_set_lowers() {
    for raw in [BROADCAST_TAKEOVER, MOB_RULE, TIBALT] {
        lowered(raw);
    }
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
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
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
