//! Intervening history checkpoints (CR 603.4): cast preventing collection/resolution, creature
//! death pre-move controller + forged match proof, and entries counting current types through turn reset.
use super::*;
use mtg_witness::{check, exec, record, setup};

const JEM: &str = record!("5802aa98-a9b7-4b0d-9d7c-c3938701870d");
const BULETTE: &str = record!("4e690b82-9877-41f2-9dcd-cffdb6e3cd64");
const MALCATOR: &str = record!("0d1c6a82-943a-46bd-97ed-6055226ef2ab");
const LADY: &str = record!("356a85d9-2570-448c-a455-f4ce915a604f");
const GARGOYLES: &str = record!("6d24fc3e-eaa9-4ac8-b271-7dc83b812acf");

#[test]
fn intervening_history_cast_death_and_entries_checkpoints() {
    // Jem Lightfoote: casting Giant Growth before End stops trigger; casting in response fails resolution check.
    for cast_before in [false, true] {
        let mut g = setup(
            &[JEM],
            "any; 0B Jem Lightfoote, Sky Explorer; 0H Giant Growth; 0B Forest; libs Island*6",
        );
        if cast_before {
            exec(&mut g, "play 1 t=0 pay=2 check");
        }
        exec(&mut g, "to End");
        assert_eq!(triggered(&g), !cast_before);
        if !cast_before {
            exec(&mut g, "restore; play 1 t=0 pay=2 prio");
            assert_eq!(turn_history(&g, 0).filter(|f| matches!(f, HistoryFact::Cast { cast } if matches!(cast.from, Zone::Hand { .. }))).count(), 1);
            exec(&mut g, "settle");
        }
        assert_eq!(
            turn_history(&g, 0)
                .filter(|f| matches!(f, HistoryFact::Drew {}))
                .count(),
            0
        );
        assert_restorable(&g);
    }

    // Bulette: creature death recorded under pre-move controller (seat 1); forged match proof rejected.
    let mut g = setup(
        &[BULETTE],
        "any; 0B Bulette; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain; libs Island*6",
    );
    exec(&mut g, "play 2 t=1 pay=3 check");
    assert!(!turn_history(&g, 0).any(|f| matches!(f, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
    assert!(turn_history(&g, 1).any(|f| matches!(f, HistoryFact::Moved { to: Some(Zone::Graveyard { .. }), appearance, .. } if appearance.characteristics.has_type(CardKind::Creature))));
    assert!(turn_history(&g, 1).any(|f| matches!(
        f,
        HistoryFact::Moved {
            from: Some(Zone::Battlefield),
            ..
        }
    )));
    drive(&mut g, &[], triggered);
    let mut forged = g.fork();
    let StackKind::Triggered {
        match_condition: Some(ck),
        ..
    } = &mut forged.state.rules.stack.last_mut().unwrap().kind
    else {
        panic!()
    };
    assert_eq!(ck.observed, [Observed::Value(1.into())]);
    ck.observed[0] = Observed::Value(2.into());
    assert!(
        forged
            .validate_state()
            .unwrap_err()
            .contains("invalid trigger match condition proof")
    );
    exec(&mut g, "settle");
    check(&g, "ctr 0:+1=1");

    // Malcator, Lady of Laughter, Gargoyle Flock: entry type counts, forged duplicate history rejected,
    // end-step intervening checks, and turn-boundary reset.
    let mut g = setup(
        &[MALCATOR, LADY, GARGOYLES],
        "any; 0H Malcator, Purity Overseer; 0B Lady of Laughter; 0B Gargoyle Flock; \
         0B Island; 0B Plains; 0B Island; 0H Island; libs Island*6",
    );
    exec(&mut g, "land 6; play 0 pay=3,4,5 check");
    let entries = |g: &Game, rule: fn(&Characteristics) -> bool| {
        turn_history(g, 0).filter(|f| matches!(f, HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. } if rule(&appearance.characteristics))).count()
    };
    assert_eq!(
        (
            entries(&g, |c| c.has_type(CardKind::Artifact)),
            entries(&g, |c| c.has_type(CardKind::Creature)),
            entries(&g, |c| !c.has_type(CardKind::Land))
        ),
        (1, 2, 2)
    );
    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let dup = forged.state.rules.history.records.last().unwrap().clone();
    forged.state.rules.history.records.push(dup);
    assert_forgery_rejected(&g, forged, "snapshot history occurrence invariant");

    let (malcator, lady, gargoyles) = (g.obj(0), g.obj(1), g.obj(2));
    exec(&mut g, "to End; settle_order");
    assert_eq!(intervening(&g, malcator), [(true, false)]);
    assert_eq!(intervening(&g, lady), [(true, true), (false, true)]);
    assert_eq!(intervening(&g, gargoyles), [(true, true), (false, true)]);
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::Drew {}))
            .count(),
        1
    );
    let turn0 = g.state.rules.turn.number;
    drive(&mut g, &[], |g| g.state.rules.turn.number > turn0);
    assert_eq!(entries(&g, |_| true), 0);
    assert_restorable(&g);
}
