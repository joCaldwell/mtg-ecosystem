use mtg_contracts::kir::{Context, Env, KirError, Node, Tiers};
use mtg_core::testkit::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    sync::Arc,
};
mod architecture_transaction_tests;
mod budget_query_tests;
mod data_rules_tests;
mod decision_tests;
mod formats_tests;
mod kernel_control_tests;
mod prepared_sharing_tests;
mod state_ownership_tests;
mod advance_report {
    use super::*;
    mod tests;
}
mod history {
    use super::*;
    pub use mtg_core::testkit::history::*;
    mod tests;
}
mod match_admission {
    use super::*;
    mod match_profile_validation_tests;
}
mod permitted_history {
    use super::*;
    mod tests;
}
mod snapshot_codec {
    use super::*;
    pub use mtg_core::testkit::snapshot_codec::*;
    mod streaming_tests;
    mod tests;
}
mod state_digest {
    use super::*;
    pub use mtg_core::testkit::state_digest::*;
    mod cache_tests;
}
mod stored_history {
    use super::*;
    pub use mtg_core::testkit::stored_history::*;
    mod tests;
}
mod visibility {
    use super::*;
    mod index_tests;
}

pub(super) fn j<T: DeserializeOwned>(s: &str) -> T {
    serde_json::from_str(s).unwrap()
}
pub(super) fn jval<T: DeserializeOwned>(v: serde_json::Value) -> T {
    serde_json::from_value(v).unwrap()
}
pub(super) fn patch_def(cat: &mut Catalog, name: &str, f: impl FnOnce(&mut Definition)) {
    let d = cat.definitions.iter_mut().find(|d| d.name == name).unwrap();
    d.source_labels = None;
    f(d);
    d.capabilities = d.requirements();
}
pub(crate) fn edit_def(k: FixtureCatalog, n: &str, f: impl FnOnce(&mut Definition)) -> Catalog {
    let mut cat = k.get().clone();
    patch_def(&mut cat, n, f);
    cat
}
pub(super) fn pass_round(g: &mut Game) {
    for _ in 0..g.live_players().len() {
        Driver::pass(g);
    }
}
pub(super) fn pick_cand(g: &mut Game, c: &Candidate<Rules>) {
    let d = g.req();
    g.reply(&d, d.pick_one(c).unwrap());
}
pub(super) fn pick_flag(g: &mut Game, flag: Flag) {
    pick_cand(g, &Candidate::Flag { flag });
}
pub(super) fn pass_to(g: &mut Game, reason: Reason<Rules>) -> Decision<Rules> {
    loop {
        let d = g.req();
        if d.reason == reason {
            return d;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
}
pub(crate) fn pass_pick() -> Answer {
    Answer::Pick {
        picks: vec![vec![0]],
    }
}
pub(crate) fn view_chain(it: impl IntoIterator<Item = PermittedView>) -> String {
    it.into_iter().fold(String::new(), |acc, view| {
        let mut s = Sha256Sink::new();
        s.update(VIEW_HISTORY_DOMAIN);
        s.update(acc.as_bytes());
        s.update(b"\0");
        s.update(canonical(&view).unwrap().as_bytes());
        s.finalize_hex()
    })
}
pub(super) fn finish_pay(undo_on_failure: bool) -> Answer {
    Answer::Pay {
        pay: PayAnswer::Finish { undo_on_failure },
    }
}
pub(super) fn land_return() -> Prepared {
    FixtureCatalog::Base.admit(ScenarioConfig::land_return())
}
pub(super) fn foundations_pod(seed: [u8; 32], first: PlayerId) -> Prepared {
    let cfg = MatchConfig::for_profile("commander-foundations-v1", seed, first).unwrap();
    Prepared::admit_pod(FixtureCatalog::Match.get().clone(), cfg).unwrap()
}
pub(crate) fn payment_inputs() -> Vec<AcceptedInput> {
    let raw: serde_json::Value = j(include_str!(
        "../../../../../tests/fixtures/payment-inputs.json"
    ));
    jval(raw["accepted_inputs"].clone())
}
pub(super) fn susp1(g: &mut Game) {
    assert!(matches!(
        g.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
}
pub(super) fn ans(g: &mut Game, a: Answer) {
    let d = g.req();
    g.reply(&d, a);
}
pub(super) fn finish_query(g: &Game, mut res: QueryResult, step: u64) -> QueryValue {
    for _ in 0..100_000 {
        res = match res {
            QueryResult::Complete(v) => return v,
            QueryResult::Incomplete { work, .. } => g.resume_work(work, Budget::new(step)),
            QueryResult::Rejected(e) => panic!("query rejected: {e:?}"),
        };
    }
    panic!("query made no progress")
}
pub(super) fn observe_q(g: &Game, v: PlayerId, init: u64, step: u64) -> Observation {
    let QueryValue::Observation(o) = finish_query(g, g.observe(v, Budget::new(init)), step) else {
        panic!("expected observation")
    };
    o
}
pub(super) fn assert_both_restore_err(p: &Prepared, raw: &str) {
    assert!(Game::restore(p.clone(), raw).is_err());
    assert!(Game::restore_from_reader(p.clone(), &mut Cursor::new(raw.as_bytes())).is_err());
}
pub(super) fn rehash_snap(raw: &str, f: impl FnOnce(&mut Snapshot)) -> String {
    let mut forged: Snapshot = strict_read(raw).unwrap();
    f(&mut forged);
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
pub(super) fn rehash_json(raw: &str, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = j(raw);
    f(&mut v);
    let mut forged: Snapshot = jval(v);
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
pub(super) fn snap_ref<'a>(g: &'a Game, state_sha256: &'a str) -> SnapshotRef<'a> {
    SnapshotRef {
        snapshot_version: mtg_core::testkit::formats::SNAPSHOT_VERSION,
        build_id: build_id(),
        catalog_digest: &g.prepared.catalog_digest,
        profile_digest: &g.prepared.profile_digest,
        state_sha256,
        state: &g.state,
        trace: &g.trace,
    }
}
pub(super) fn rich_view() -> PermittedView {
    use serde_json::json;
    let g = Game::new(land_return());
    let lv = g.state.knowledge.visibility[0].last_view.as_ref().unwrap();
    let mut v = serde_json::to_value(lv).unwrap();
    let o = &mut v["objects"][0];
    o["oracle_id"] = "serialization:雪\n\u{0}".into();
    (o["marked_damage"], o["attack_ready"], o["tapped"]) = ("-7".into(), true.into(), true.into());
    let h = v["objects"][0]["handle"].clone();
    let t = json!({"announced": h, "current": null});
    v["setup"] = json!({"round": 3, "phase": "bottom", "players": [{"player": 3, "kept": false, "mulligans_taken": 3}]});
    v["effects"] = json!([{"effect": "continuous", "handle": "effect:雪", "origin": {"source": t, "oracle_id": "source:雪", "controller": 2}, "targets": [t], "changes": [{"change": "power_toughness", "deltas": [{"power": "-2", "toughness": "3"}]}], "duration": {"duration": "end_of_turn", "turn": 777}}]);
    v["combat"] = json!([{"attacker": h, "defender": 3, "blocked": true, "blockers": [h, h]}]);
    (v["active"], v["priority"], v["live_turn_order"]) = (0.into(), 0.into(), json!([3, 1]));
    v["commanders"] = json!([{"designation": "past:雪", "oracle_id": "commander", "history": {"owner": 2, "color_identity": ["B", "G"], "command_casts": {"2": "11", "10": "-13"}, "combat_damage": {"3": "21"}}}]);
    v["stack"] = json!([{"triggered": {"handle": "trigger", "source": t, "oracle_id": "trigger-source", "ability": VisibleTriggerAbility::<ObjectHandle>::Intrinsic { index: 2 }}, "entity_targets": [{"entity": "player", "player": 1}, {"entity": "object", "object": t}], "handle": "stack", "stack_targets": [{"announced": "past-stack", "current": null, "legal": false}], "spell": h, "ability": {"handle": "ability", "source": t, "oracle_id": "ability-source", "ability": ActivatedAbilityIdentity::<ObjectHandle>::Printed { index: 0 }}, "player_targets": [2], "controller": 1, "cast_complete": true, "targets": [t]}]);
    jval(v)
}
pub(super) fn kir_check(
    node: &Node,
    context: Context,
    source_zone: FunctioningZone,
    targets: &[TargetSpec],
    event: Option<&TriggerCondition>,
) -> Result<Tiers, KirError> {
    let (in_combat, granted, announced_x) = (false, false, false);
    let (single_cost_object, chosen_counter_removal) = (false, false);
    let env = Env {
        in_combat,
        linked_costs: &[],
        linked_type: false,
        aura: false,
        granted,
        context,
        source_zone,
        targets,
        event,
        announced_x,
        divided: false,
        single_cost_object,
        exiles_graveyard_source: false,
        chosen_counter_removal,
    };
    mtg_contracts::kir::check(node, &env).map(|d| d.tiers)
}
