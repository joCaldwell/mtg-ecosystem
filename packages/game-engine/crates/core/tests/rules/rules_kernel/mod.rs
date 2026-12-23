use crate::support::{finish_pay, gy, hand, lib, pick, q};
use mtg_core::testkit::*;
use std::{collections::BTreeMap, sync::Arc};

mod combat_tests;
mod commander_tests;
mod contracts_view_tests;
mod core_unit_tests;
mod damage_life_tests;
mod departure_tests;
mod event_tests;
mod payment_tests;
mod setup_tests;
mod spending_tests;
mod stack_tests;
mod static_tests;
mod turns_tests;

fn p(n: u8) -> PlayerId {
    PlayerId(n)
}
fn c(n: u32) -> CardId {
    CardId(n)
}
fn base_game(cfg: ScenarioConfig) -> Game {
    Game::new(FixtureCatalog::Base.admit(cfg))
}
fn sr_game() -> Game {
    base_game(ScenarioConfig::stack_response())
}
fn oid(card: u32, incarnation: u32) -> ObjectId {
    ObjectId {
        face: Default::default(),
        card: c(card),
        incarnation,
    }
}
fn mcost(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: q(generic),
        colored: colored.to_vec(),
    }
}
/// Spends these amounts of the plain mana in the decision's pool; a color it
/// doesn't hold names no entry.
fn spend_pay(d: &Decision<Rules>, colors: BTreeMap<Color, Quantity>) -> Answer {
    let Shape::Pay { pool, .. } = &d.shape else {
        panic!("no payment: {d:?}")
    };
    let entry = |color| pool.0.iter().position(|mana| mana.color == color);
    let units = (colors.into_iter())
        .map(|(color, amount)| GroupSpend {
            group: entry(color).unwrap_or(pool.0.len()) as u32,
            amount,
        })
        .collect();
    Answer::Pay {
        pay: PayAnswer::Spend { units },
    }
}
fn colors(amounts: &[(Color, i64)]) -> ManaUnits {
    let amounts = amounts.iter().map(|(color, n)| (*color, q(*n)));
    amounts.collect::<BTreeMap<_, _>>().into()
}
fn leaf(proposed: ProposedEvent) -> EventGroup {
    EventGroup::Occurrence { proposed }
}
fn mv(object: ObjectId, destination: Zone) -> ProposedEvent {
    ProposedEvent::Move {
        object,
        destination,
    }
}
fn commit_ord(g: &mut Game, cause: BatchCause, items: Vec<ProposedEvent>) -> CommittedBatch {
    let grp = EventGroup::Ordered {
        children: items.into_iter().map(leaf).collect(),
    };
    g.commit_batch(cause, grp).unwrap()
}
fn obs(g: &Game, seat: u8) -> Observation {
    crate::support::observe(g, p(seat))
}
fn incomp(res: QueryResult) -> Work {
    let QueryResult::Incomplete { work, .. } = res else {
        panic!()
    };
    work
}
fn assert_q_rej(res: QueryResult, want: QueryRejection) {
    assert!(matches!(res, QueryResult::Rejected(r) if r == want));
}
fn restore(g: &Game, snap: &str) -> Result<Game, String> {
    Game::restore(g.prepared.as_ref().clone(), snap)
}
fn roundtrip_work(g: &Game, snap: &str, work: &Work) -> (Game, Work) {
    let saved = g.save_work(work).unwrap();
    let rest = restore(g, snap).unwrap();
    let rec = rest.restore_work(&saved).unwrap();
    (rest, rec)
}
fn verify_resumable_receipt(g: &mut Game, tok: DecisionToken, a: Answer, check_ver: bool) {
    let before = g.snapshot().unwrap();
    let work = incomp(g.check_player_response(p(0), tok, a, Budget::new(0)));
    if check_ver {
        let saved = g.save_work(&work).unwrap();
        let wv: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(wv["work_version"], formats::WORK_VERSION);
    }
    let val = |gm: &Game, res| match crate::support::complete(gm, res) {
        QueryValue::Validated(r) => r,
        _ => panic!(),
    };
    let (rest, rec) = roundtrip_work(g, &before, &work);
    let foreign = val(&rest, rest.resume_work(rec, Budget::new(1)));
    assert!(g.submit(foreign).is_err() && g.snapshot().unwrap() == before);
    let stale = incomp(g.observe(p(0), Budget::new(0)));
    let receipt = val(g, g.resume_work(work, Budget::new(1)));
    g.submit(receipt).unwrap();
    let res = g.resume_work(stale, Budget::unlimited());
    assert_q_rej(res, QueryRejection::StaleOrForeignWork);
    g.req();
}
fn obj_mut(g: &mut Game, card: u32) -> &mut Object {
    g.state.rules.objects.get_mut(&c(card)).unwrap()
}
fn lib_mut(g: &mut Game, seat: u8) -> &mut Vec<CardId> {
    g.state.rules.libraries.get_mut(&p(seat)).unwrap()
}
fn diag_n(g: &Game, f: impl Fn(&Event) -> bool) -> usize {
    g.trace().diagnostics().filter(|e| f(e)).count()
}
fn match_game(name: &str, cards: &[(u8, char, &str)]) -> Game {
    let mut b = Board::new(FixtureCatalog::Match.get().clone(), name);
    for &(seat, z, nm) in cards {
        b = match z {
            'b' => b.battlefield(seat, nm),
            'h' => b.hand(seat, nm),
            _ => b.library_card(nm, seat),
        };
    }
    Game::new(b.empty_libraries().prepare())
}
fn pass_n(g: &mut Game, n: usize) -> Decision<Rules> {
    for _ in 0..n {
        Driver::pass(g);
    }
    g.req()
}
fn pass_round(g: &mut Game) {
    pass_n(g, g.live_players().len());
}
fn ans(g: &mut Game, seat: Option<u8>, a: Answer) {
    use PayAnswer::Finish;
    let fin = matches!(a, Answer::Pay { pay: Finish { .. } });
    let r = g.req();
    if let Some(s) = seat {
        assert_eq!(r.player, p(s));
    }
    g.reply(&r, a);
    if fin {
        g.complete_test_mana();
    }
}
fn reject_resp(g: &mut Game, player: PlayerId, a: Answer) {
    let r = g.req();
    let before = g.snapshot().unwrap();
    assert!(g.respond(player, r.id, a).is_err() && g.snapshot().unwrap() == before);
}
fn assert_commit_err<T>(g: &mut Game, f: impl FnOnce(&mut Game) -> Result<T, String>) {
    let (st, tr, tok) = (g.state.clone(), g.trace.clone(), g.state_token);
    assert!(f(g).is_err() && g.state == st && g.trace == tr && tok == g.state_token);
}
fn reject_forged_snaps(g: &Game, muts: &[fn(&mut Snapshot)]) {
    let snap = g.snapshot().unwrap();
    for m in muts {
        assert!(restore(g, &rehash_snap(&snap, m)).is_err());
    }
}
fn reject_forged_json(g: &Game, muts: &[fn(&mut serde_json::Value)]) {
    let snap = g.snapshot().unwrap();
    for m in muts {
        assert!(restore(g, &rehash_json(&snap, m)).is_err());
    }
}
fn assert_replay_eq(g: &Game) {
    let prep = g.prepared.as_ref().clone();
    let r = Game::replay_with_trace(prep, &g.replay_journal(), g.trace.mode).unwrap();
    assert!(r.state == g.state && r.trace == g.trace);
}
fn compare_views(l: &Game, r: &Game, seats: &[u8]) {
    for &s in seats {
        assert_eq!(obs(l, s), obs(r, s));
    }
}
fn pair_dec(l: &mut Game, r: &mut Game, seats: &[u8]) -> (Decision<Rules>, Decision<Rules>) {
    for _ in 0..100 {
        let (a, b) = (l.advance(Budget::new(1)), r.advance(Budget::new(1)));
        compare_views(l, r, seats);
        match (a, b) {
            (Advance::Suspended { .. }, Advance::Suspended { .. }) => {}
            (Advance::AwaitingDecision(a), Advance::AwaitingDecision(b)) => return (a, b),
            pair => panic!("pair diverged: {pair:?}"),
        }
    }
    panic!("pair did not settle")
}
fn sr_land(player: u8) -> CardId {
    c([0, 3, 5, 7][usize::from(player)])
}
fn sr_spell(player: u8) -> CardId {
    c(sr_land(player).0 + 1)
}
fn dmg_occ(source: ObjectId, ctrl: u8, recipient: DamageRecipient, amt: i64) -> DamageOccurrence {
    DamageOccurrence {
        source,
        controller: p(ctrl),
        recipient,
        amount: q(amt),
    }
}

/// Edit a typed snapshot and re-hash its state so only semantic checks can reject it.
pub(crate) fn rehash_snap(raw: &str, f: impl FnOnce(&mut Snapshot)) -> String {
    let mut forged: Snapshot = strict_read(raw).unwrap();
    f(&mut forged);
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
/// Edit snapshot JSON, then re-hash its typed state so only semantic checks can reject it.
pub(crate) fn rehash_json(raw: &str, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_str(raw).unwrap();
    f(&mut v);
    let mut forged: Snapshot = serde_json::from_value(v).unwrap();
    forged.state_sha256 = digest(&forged.state).unwrap();
    canonical(&forged).unwrap()
}
