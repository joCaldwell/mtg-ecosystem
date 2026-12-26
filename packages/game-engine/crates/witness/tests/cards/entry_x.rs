//! CR 107.3i/m, 202.3e, 400.7, 608.3f, 707.10: entry-trigger X carrier, copied/reanimated X, {X}{X} costs and ravenous.
use history_query::HistoryFact;
use mtg_contracts::kir::{Pred, StackPlace, TargetKind, Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{exec, record, reject_forged, setup};

const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
pub(super) const WALKING_BALLISTA: &str = record!("4b515bb0-f275-4400-8032-3173b799ab40");
const FLOODWATER_DAM: &str = record!("a3947473-0f57-4937-bb1c-f20969144415");
const TERMAGANT_SWARM: &str = record!("e7d8b8ea-07d7-4b6c-aa49-6a2ad185a304");
const ZOANTHROPE: &str = record!("e7d79fbe-b02c-41c7-8b0a-6477feb1da7a");

pub(crate) fn permanent_spell_copier() -> Definition {
    let mut copier = mtg_witness::lower(TWINCAST);
    (copier.oracle_id, copier.name) = (
        "c6b478b9-c6e0-4cbc-a21a-0dc774570448".into(),
        "Synthetic Permanent Spell Copier".into(),
    );
    copier.spell.as_mut().unwrap().targets[0].things =
        vec![TargetKind::stack(StackPlace::SPELLS, Pred::default())];
    assert_eq!(definition_tiers(&copier).unwrap(), Tiers::EXECUTES);
    copier
}

fn draws(g: &Game) -> usize {
    turn_history(g, 0)
        .filter(|f| matches!(f, HistoryFact::Drew {}))
        .count()
}

fn pass_until(g: &mut Game, done: impl Fn(&Game) -> bool) {
    g.pass_until(|g, d| d.reason == Reason::Priority && done(g));
}

fn entry_trigger(g: &Game) -> bool {
    matches!(g.top().map(|e| &e.kind), Ok(StackKind::Triggered { .. }))
}

fn carriers(g: &Game) -> Vec<Option<(StackId, Quantity)>> {
    g.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|r| match &r.fact {
            HistoryFact::Moved {
                to: Some(Zone::Battlefield),
                completing_spell,
                ..
            } => Some(completing_spell.as_ref().map(|s| (s.stack_id, s.x.clone()))),
            _ => None,
        })
        .collect()
}

#[test]
fn gadwick_entry_x_for_cast_copy_and_reanimate() {
    // Cast X=3: carries X across recovery, rejects forged/removed completing_spell, draws 3.
    let mut g = setup(
        &[GADWICK],
        "any; 0H Gadwick, the Wizened; 0B Island*6; libs Island*92",
    );
    exec(&mut g, "cast 0; x 3; req");
    let spell = g.top().unwrap().id;
    exec(&mut g, "pay 1..=6");
    pass_until(&mut g, entry_trigger);
    assert_eq!(carriers(&g), [Some((spell, 3.into()))]);
    exec(&mut g, "recover");
    reject_forged(
        &g,
        |s| {
            s["history"]["records"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["fact"]["completing_spell"].is_object())
                .unwrap()["fact"]
                .as_object_mut()
                .unwrap()
                .remove("completing_spell");
        },
        "completing spell movement invariant",
    );
    reject_forged(
        &g,
        |s| {
            s["history"]["records"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r["fact"]["completing_spell"].is_object())
                .unwrap()["fact"]["completing_spell"]["x"] = serde_json::json!("5");
        },
        "completing spell movement invariant",
    );
    exec(&mut g, "settle_stack; chk zone 0=B; recover");
    assert_eq!(draws(&g), 3);

    // Copied permanent spell carries X=2 and draws 2 before original resolves.
    let mut g = mtg_witness::board_defs([mtg_witness::lower(GADWICK), permanent_spell_copier()])
        .hand(0, "Gadwick, the Wizened")
        .hand(0, "Synthetic Permanent Spell Copier")
        .battlefield_n(0, "Island", 7)
        .libraries("Island", 92)
        .start();
    exec(&mut g, "cast 0; x 2; req");
    let orig = g.top().unwrap().id;
    exec(&mut g, "pay 2..=6; cast 1; t s0; pay 7..=8");
    pass_until(&mut g, entry_trigger);
    let [Some((copy, x))] = &carriers(&g)[..] else {
        panic!("one carrier")
    };
    assert!(*copy != orig && *x == 2.into() && g.state.rules.stack.iter().any(|e| e.id == orig));
    exec(&mut g, "recover; pass");
    pass_until(&mut g, |g| {
        g.state.rules.stack.last().map(|e| e.id) == Some(orig)
    });
    assert_eq!(draws(&g), 2);

    // Reanimated Gadwick has no completing_spell carrier and draws 0.
    let mut g = setup(
        &[GADWICK, REANIMATE],
        "any; 0G Gadwick, the Wizened; 0H Reanimate; 0B Swamp; libs Island*92",
    );
    exec(&mut g, "play 1 t=0 pay=2 prio");
    pass_until(&mut g, entry_trigger);
    assert_eq!(carriers(&g), [None]);
    exec(&mut g, "recover; settle_stack");
    assert_eq!(draws(&g), 0);
}

#[test]
fn double_x_costs_count_both_symbols_on_stack_and_activation() {
    let mut g = setup(
        &[WALKING_BALLISTA, FLOODWATER_DAM],
        "any; 0H Walking Ballista; 0B Island*4; 0B Floodwater Dam; 0B Island*5; 0B Forest*2; libs Island*92",
    );
    exec(&mut g, "cast 0; x 2; req; chk reason=Pay; chk cost=4");
    assert_eq!(g.observe_seat(1).view.stack[0].mana_value, Some(4.into()));
    exec(&mut g, "pay 1..=4; settle_stack; chk ctr 0:+1=2");
    assert_eq!(
        g.definition(CardId(0))
            .unwrap()
            .characteristics
            .printed_mana_value(),
        0.into()
    );
    exec(
        &mut g,
        "act 5; x 2; req; chk reason=Targets; t 11,12; req; chk reason=Pay; chk cost=5; pay 6..=10; settle_stack; chk tap 11=y; chk tap 12=y",
    );
}

#[test]
fn ravenous_counters_and_draw_follow_x() {
    mtg_witness::lower_tiers(ZOANTHROPE, Tiers::EXECUTES);
    // CR 702.156a, 603.4: X=4 enters with 4 counters and never triggers.
    let mut g = setup(
        &[TERMAGANT_SWARM],
        "any; 0H Termagant Swarm; 0B Forest*5; libs Island*92",
    );
    exec(
        &mut g,
        "cast 0; x 4; req; pay 1..=5; settle_stack; chk ctr 0:+1=4",
    );
    assert_eq!(draws(&g), 0);
    // CR 107.3m, 707.10: twice X is evaluated inside the copy's entry
    // replacement, even though there is no cast of the copy.
    let mut g = mtg_witness::board_defs([
        mtg_witness::lower(record!("7f2579ef-0422-4cb1-a0f8-6ad0d942515b")),
        permanent_spell_copier(),
    ])
    .hand(0, "Banquet Guests")
    .hand(0, "Synthetic Permanent Spell Copier")
    .battlefield_n(0, "Forest", 4)
    .battlefield(0, "Plains")
    .battlefield_n(0, "Island", 2)
    .libraries("Island", 92)
    .start();
    exec(
        &mut g,
        "cast 0; x 3; req; pay 2..=6; cast 1; t s0; pay 7..=8; settle_stack; recover; chk ctr T0:+1=6; chk ctr 0:+1=6",
    );
    // X=5 and its copy (CR 707.10) each enter with 5 counters and draw.
    let mut g = mtg_witness::board_defs([
        mtg_witness::lower(TERMAGANT_SWARM),
        permanent_spell_copier(),
    ])
    .hand(0, "Termagant Swarm")
    .hand(0, "Synthetic Permanent Spell Copier")
    .battlefield_n(0, "Forest", 6)
    .battlefield_n(0, "Island", 2)
    .libraries("Island", 92)
    .start();
    exec(
        &mut g,
        "cast 0; x 5; req; pay 2..=7; cast 1; t s0; pay 8..=9; settle_stack; chk ctr 0:+1=5",
    );
    assert_eq!(draws(&g), 2);
}
