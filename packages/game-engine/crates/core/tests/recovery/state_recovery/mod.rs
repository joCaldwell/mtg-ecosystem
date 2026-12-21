use crate::support::{complete, finish_pay, observe, payment_inputs, pick, pick_flag};
use mtg_core::testkit::*;
use serde::de::DeserializeOwned;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    sync::Arc,
};
mod architecture_transaction_tests;
mod budget_query_tests;
mod data_rules_tests;
mod formats_tests;
mod kernel_control_tests;
mod prepared_sharing_tests;
mod match_admission {
    use super::*;
    mod match_profile_validation_tests;
}
mod snapshot_codec {
    use super::*;
    pub use mtg_core::testkit::snapshot_codec::*;
    mod streaming_tests;
    mod tests;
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
    pick(0)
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
pub(super) fn susp1(g: &mut Game) {
    assert!(matches!(
        g.advance(Budget::new(1)),
        Advance::Suspended { .. }
    ));
}
pub(super) fn land_return() -> Prepared {
    FixtureCatalog::Base.admit(ScenarioConfig::land_return())
}
pub(super) fn foundations_pod(seed: [u8; 32], first: PlayerId) -> Prepared {
    let cfg = MatchConfig::for_profile("commander-foundations-v1", seed, first).unwrap();
    Prepared::admit_pod(FixtureCatalog::Match.get().clone(), cfg).unwrap()
}
pub(super) fn ans(g: &mut Game, a: Answer) {
    let d = g.req();
    g.reply(&d, a);
}
pub(super) fn assert_both_restore_err(p: &Prepared, raw: &str) {
    assert!(Game::restore(p.clone(), raw).is_err());
    assert!(Game::restore_from_reader(p.clone(), &mut Cursor::new(raw.as_bytes())).is_err());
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

/// Edit a typed snapshot and re-hash its state so only semantic checks can reject it.
fn rehash_snap(raw: &str, f: impl FnOnce(&mut Snapshot)) -> String {
    let mut forged: Snapshot = strict_read(raw).unwrap();
    f(&mut forged);
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
/// Edit snapshot JSON, then re-hash its typed state so only semantic checks can reject it.
fn rehash_json(raw: &str, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_str(raw).unwrap();
    f(&mut v);
    let mut forged: Snapshot = serde_json::from_value(v).unwrap();
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
