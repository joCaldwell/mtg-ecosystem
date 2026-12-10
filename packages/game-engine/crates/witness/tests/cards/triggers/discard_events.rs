//! Cycle & filtered discard triggers: cycle observers, actual journal ZoneAction/HistoryFact,
//! cleanup land discard, first-cycle-each-turn history gate, and account rejection.
//! CR 603.2, 603.10, 701.9a, 702.29a/d.
use super::*;
use mtg_witness::{check, exec, record, setup};

const STOIC_CHAMPION: &str = record!("1203a80f-11ac-46ed-aa2a-5a6782b6303d");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");
const HORROR: &str = record!("6de20c2c-b8a8-4f12-897b-a2f55d7eed87");
const GREEN_GOBLIN: &str = record!("d1f1e48f-f1f4-497f-9112-79159d2f443b");
const VALIANT_RESCUER: &str = record!("c9de9f0b-bf07-4171-b54d-69033424a212");

fn collected(g: &Game, source: ObjectId) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| matches!(e, Event::TriggerCollected { source: s, .. } if *s == Some(source)))
        .count()
}

#[test]
fn discard_and_cycling_triggers_observers_filters_and_first_each_turn() {
    crate::account_rejects(HORROR, "account:other:context");

    // Cycling another Fox triggers own Fox (+1/+1) and opp Stoic Champion (+2/+2), not cycled Fox in GY.
    let mut g = setup(
        &[FLOURISHING_FOX, STOIC_CHAMPION],
        "0B Flourishing Fox; 1B Stoic Champion; 0H Flourishing Fox; 0B Plains; libs Island*6",
    );
    let (fox, champ, cycled) = (g.obj(0), g.obj(1), g.obj(2));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::Discards { cycled: true, .. }
    ));
    g.actual_journal = Some(Box::default());
    exec(&mut g, "act 2; pay 3");
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 3);
    exec(&mut g, "restore; settle");
    check(&g, "ctr 0:+1=1");
    assert_eq!([fox, champ].map(|o| collected(&g, o)), [1, 1]);
    let journal = g.actual_journal.take().unwrap();
    let actions: Vec<_> = journal
        .actuals
        .iter()
        .filter_map(|m| m.facet(FacetKind::ZoneAction).map(|a| (m, a)))
        .collect();
    assert!(
        matches!(actions.as_slice(), [(m, Facet::ZoneAction(ZoneAction::Discard { player: PlayerId(0), cycled: true }))]
        if m.zone_change().is_some_and(|mv| mv.previous == cycled))
    );
    assert_eq!(
        journal
            .ledger
            .records
            .iter()
            .filter(|r| matches!(r.fact, HistoryFact::Discarded { cycled: true }))
            .count(),
        1
    );
    g.checked_recoverable();

    // Cleanup discard of Island: triggers Green Goblin's land row (tapped Treasure), not Fox's cycle row.
    let mut g = setup(
        &[FLOURISHING_FOX, GREEN_GOBLIN],
        "step=End; 0B Flourishing Fox; 0B Green Goblin, Nemesis; 0H Island*8; libs Island*6",
    );
    let (fox, goblin) = (g.obj(0), g.obj(1));
    assert!(
        matches!(g.definition(CardId(1)).unwrap().triggered[1].condition.pattern(), EventPattern::Discards { card, .. } if card.reads_characteristics())
    );
    exec(&mut g, "pass 4");
    assert_eq!(g.req().reason, Reason::Discard);
    exec(&mut g, "pickc 2");
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 1);
    exec(&mut g, "restore; settle");
    assert_eq!([fox, goblin].map(|o| collected(&g, o)), [0, 1]);
    let tok = g.tokens(0, None);
    assert_eq!(tok.len(), 1);
    assert!(g.current(tok[0]).unwrap().tapped);

    // Valiant Rescuer: first cycle each turn triggers once across two Fox cycles; ledger counts both.
    let mut g = setup(
        &[VALIANT_RESCUER, FLOURISHING_FOX],
        "0B Valiant Rescuer; 0H Flourishing Fox*2; 0B Plains*2; libs Island*6",
    );
    let rescuer = g.obj(0);
    let cond = &g.definition(CardId(0)).unwrap().triggered[0].condition;
    assert!(matches!(
        cond.pattern(),
        EventPattern::Discards { cycled: true, .. }
    ));
    let want = mtg_contracts::kir::HistoryQuery::event_prefix(
        cond.pattern(),
        mtg_contracts::kir::HistoryPlayer::EventPlayer,
    )
    .unwrap()
    .compare(mtg_contracts::kir::Cmp::Exactly, 1.into());
    assert_eq!(cond.match_if(), Some(&want));
    exec(
        &mut g,
        "act 1; pay 3; restore; settle; act 2; pay 4; restore; settle",
    );
    assert_eq!(
        turn_history(&g, 0)
            .filter(|f| matches!(f, HistoryFact::Discarded { cycled: true }))
            .count(),
        2
    );
    assert_eq!(collected(&g, rescuer), 1);
    check(&g, "tok 0=1");
}
