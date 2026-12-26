//! Golden wire shapes for Snapshot, SavedWork and SearchCaptureData, tracked
//! as generated `crates/core/formats/*.shape` files.
//! Observation's wire is the SDK schema snapshot (`sdk_schema_export`).
use super::*;
use mtg_contracts::kir::{Pred, StackPlace, TargetKind};
use mtg_contracts::{
    Act, CastDeparture, CastForm, CastKeyword, CastOption, CastRole, CastZone, Cost, CostN,
    CostTerm, ModeCost, On, Price, Things, canonical,
};
use mtg_core::testkit::formats::*;
use serde_json::{Value, json};

const W: FixtureCatalog = FixtureCatalog::Witness;
const B: FixtureCatalog = FixtureCatalog::Base;
const M: FixtureCatalog = FixtureCatalog::Match;
const PROLIFERATE: &str = r#"{"node":{"choose":{"body":{"choose":{"body":{"do":{"number":{"number":"fixed","count":"1"},"proliferate":true,"on":{"pool":{"id":0,"ref":"bound_var"},"set":"pool"},"players":{"player":"is","who":{"id":1,"ref":"bound_var"}},"verb":"add_existing_counters"}},"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"players","maximum":{"amount":"count_players","players":{"condition":{"cmp":"at_least","cond":"compare","left":{"amount":"player_counters","counter":null,"player":{"player":"is","who":{"id":2,"ref":"bound_var"}}},"right":{"amount":"fixed","value":"1"}},"player":"where","players":{"player":"each_player"},"var":2}},"minimum":{"amount":"fixed","value":"0"},"players":{"condition":{"cmp":"at_least","cond":"compare","left":{"amount":"player_counters","counter":null,"player":{"player":"is","who":{"id":2,"ref":"bound_var"}}},"right":{"amount":"fixed","value":"1"}},"player":"where","players":{"player":"each_player"},"var":2}},"var":1}},"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}},"domain":{"domain":"objects","maximum":{"amount":"count","set":{"filter":[{"atom":"counters","cmp":"at_least","counter":null,"value":"1"}],"set":"matching","zone":{"zone":"battlefield"}}},"minimum":{"amount":"fixed","value":"0"},"set":{"filter":[{"atom":"counters","cmp":"at_least","counter":null,"value":"1"}],"set":"matching","zone":{"zone":"battlefield"}}},"var":0}},"op":"kernel","source_block":0}"#;

fn snap(g: &Game) -> Value {
    j(&g.snapshot().unwrap())
}
fn jstr(v: &Value) -> String {
    serde_json::to_string(v).unwrap()
}
fn chk_fr(f: &Value) {
    assert_eq!(*f, json!(jval::<Frame>(f.clone())));
}
fn chk_err<T>(r: Result<T, String>, s: &str) {
    assert!(r.err().unwrap().contains(s), "{s}");
}
fn req1(g: &mut Game) -> Decision<Rules> {
    Driver::request(g, 1)
}
fn push_r(out: &mut Vec<Game>, g: Game) {
    assert_restorable(&g);
    out.push(g);
}
fn add_sa(k: FixtureCatalog, n: &str, raw: &str) -> Catalog {
    edit_def(k, n, |d| d.static_abilities.push(j(raw)))
}
fn edit_sp(k: FixtureCatalog, n: &str, f: impl FnOnce(&mut SpellProgram)) -> Catalog {
    edit_def(k, n, |d| f(d.spell.as_mut().unwrap()))
}
fn add_bf(mut b: Board, s: &str, raw_card: bool) -> Board {
    for x in s.split(';').filter(|x| !x.is_empty()) {
        let (seat, name) = x.split_once(':').unwrap();
        let seat: u8 = seat.parse().unwrap();
        b = if raw_card {
            b.card(name, seat, seat, Zone::Battlefield)
        } else {
            b.battlefield(seat, name)
        };
    }
    b
}
fn fin_b(b: Board, lib: Option<(&str, usize)>) -> Prepared {
    match lib {
        Some((c, n)) => b.libraries(c, n),
        None => b.empty_libraries(),
    }
    .prepare()
}
fn g0(cat: Catalog, h: &str, bf: &str) -> Game {
    g_lib(cat, h, bf, None)
}
fn g4(cat: Catalog, h: &str, bf: &str, lib: &str) -> Game {
    g_lib(cat, h, bf, Some((lib, 4)))
}
fn g_lib(cat: Catalog, h: &str, bf: &str, lib: Option<(&str, usize)>) -> Game {
    let mut b = Board::from_catalog(cat, "fmt");
    for c in h.split(';').filter(|x| !x.is_empty()) {
        b = b.hand(0, c);
    }
    Game::new(fin_b(add_bf(b, bf, false), lib))
}
fn step_p(cat: Catalog, step: TurnStep, bf: &str, lib: Option<(&str, usize)>) -> Prepared {
    fin_b(add_bf(Board::new(cat, "fmt").step(step), bf, false), lib)
}
fn mk_new(cat: Catalog, bf: &str) -> Game {
    Game::new(fin_b(add_bf(Board::new(cat, "fmt"), bf, true), None))
}
fn clone_def(base: &str, name: &str, oid: &str, f: impl FnOnce(&mut Definition)) -> Catalog {
    let mut cat = W.get().clone();
    let mut d = cat
        .definitions
        .iter()
        .find(|d| d.name == base)
        .unwrap()
        .clone();
    (d.name, d.oracle_id, d.source_labels) = (name.into(), oid.into(), None);
    f(&mut d);
    d.capabilities = d.requirements();
    cat.definitions.push(d);
    cat.definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    cat
}
fn act_ab(g: &mut Game, c: u32, index: u32) {
    let (object, ability) = (g.obj(c), ActivatedAbilityIdentity::Printed { index });
    Driver::action(g, Action::ActivateAbility { object, ability });
}
fn act_mana(g: &mut Game, c: u32) {
    let object = g.obj(c);
    Driver::action(g, Action::ActivateMana { object });
}
fn play_land(g: &mut Game, c: u32) {
    let object = g.obj(c);
    Driver::action(
        g,
        Action::PlayLand {
            object,
            under: None,
        },
    );
}
fn pick_obj(g: &mut Game, c: u32) {
    let o = g.obj(c);
    Driver::pick_object(g, o);
}
fn act_mana_pay(g: &mut Game, c: u32) {
    let o = g.obj(c);
    let a = g.next_test_decision().activate_mana(o);
    ans(g, a);
}
fn cast_pay(g: &mut Game, c: u32, tgt: Option<u32>, lands: &[u32]) {
    Driver::cast(g, CardId(c));
    if let Some(t) = tgt {
        pick_obj(g, t);
    }
    Driver::pay(g, lands);
}
fn cast_res(g: &mut Game, c: u32, tgt: Option<u32>, lands: &[u32]) {
    cast_pay(g, c, tgt, lands);
    pass_round(g);
}
fn pick_req(g: &mut Game, c: &Candidate<Rules>) {
    let d = req1(g);
    g.reply(&d, d.pick_one(c).unwrap());
}
fn pick_p(g: &mut Game, p: u8) {
    let c = Candidate::Player {
        player: PlayerId(p),
    };
    pick_req(g, &c);
}
fn pick0(g: &mut Game) {
    let d = g.req();
    g.reply(&d, d.pick_one(&d.candidates[0]).unwrap());
}
fn obs_work(g: &Game, v: PlayerId, units: u64) -> String {
    let QueryResult::Incomplete { work, .. } = g.observe(v, Budget::new(units)) else {
        panic!("susp")
    };
    let raw = g.save_work(&work).unwrap();
    let restored = g.restore_work(&raw).unwrap();
    assert_eq!(g.save_work(&restored).unwrap(), raw);
    raw
}
/// Compares the samples' shape with the generated `crates/core/formats/{name}.shape`
/// (one sorted path or key set per line, so wire changes in different places
/// merge cleanly); only `UPDATE_FORMATS=1` (`npm run engine:regen`) writes it.
fn check(name: &str, ver: u32, samples: &[String]) {
    fn is_id(k: &str) -> bool {
        let hex = k.len() >= 32 && k.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        !k.is_empty() && (k.bytes().all(|b| b.is_ascii_digit()) || hex)
    }
    fn walk(v: &Value, path: String, out: &mut BTreeSet<String>) {
        let leaf = match v {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(a) if a.is_empty() => "[]",
            Value::Array(a) => {
                a.iter().for_each(|v| walk(v, format!("{path}[]"), out));
                return;
            }
            Value::Object(m) if !m.is_empty() && m.keys().all(|k| is_id(k)) => {
                m.values().for_each(|v| walk(v, format!("{path}{{}}"), out));
                return;
            }
            Value::Object(m) => {
                m.iter()
                    .for_each(|(k, v)| walk(v, format!("{path}.{k}"), out));
                let keys: Vec<_> = m.keys().map(String::as_str).collect();
                out.insert(format!("{path} {{{}}}", keys.join(",")));
                return;
            }
        };
        out.insert(format!("{path}: {leaf}"));
    }
    let mut lines = BTreeSet::new();
    samples
        .iter()
        .for_each(|r| walk(&j(r), "$".into(), &mut lines));
    let header = format!(
        "# Generated {name} wire shape, version {ver}; do not edit. Regenerate: npm run engine:regen"
    );
    let actual: String = std::iter::once(&header)
        .chain(&lines)
        .flat_map(|l| [l.as_str(), "\n"])
        .collect();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../core/formats/{name}.shape"));
    if std::env::var_os("UPDATE_FORMATS").is_some() {
        return std::fs::write(&file, actual).unwrap();
    }
    let tracked = std::fs::read_to_string(&file).unwrap_or_default();
    let rows = |s: &str| {
        s.split_inclusive('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (old, new) = (rows(&tracked), rows(&actual));
    let first = old
        .iter()
        .zip(&new)
        .find(|(t, a)| t != a)
        .map_or(format!("{} vs {} lines", old.len(), new.len()), |(t, a)| {
            format!("tracked {t:?}, now {a:?}")
        });
    assert!(
        tracked == actual,
        "{} differs at {first}; if the wire change is intended, run npm run engine:regen \
         (UPDATE_FORMATS=1)",
        file.display()
    );
}
fn representatives() -> Vec<Game> {
    let mut g = Game::new(foundations_pod([41; 32], PlayerId(2)));
    let opening = g.fork();
    for _ in 0..20_000 {
        if !matches!(g.advance(Budget::new(4096)), Advance::Suspended { .. }) {
            break;
        }
    }
    vec![opening, g]
}

#[test]
fn capture_shape_fingerprint_is_pinned_to_capture_version() {
    use crate::search_work::search::shared_history_tests as sh;
    // Exercise both saved copy sites, including a distinct gained ability
    // origin, without adding a copy card to the search catalog.
    let block = sh::format_block_history_capture();
    let mut sample: Value = j(&block);
    let projection = &mut sample["projection"];
    let history = projection["history"].as_array_mut().unwrap();
    // Keep a detached departure alongside the public successors in the real block sample.
    for row in &mut *history {
        if let Some(appearance) = row.pointer_mut("/fact/appearance") {
            appearance.as_object_mut().unwrap().remove("predecessor_of");
        }
    }
    let participant = history
        .iter_mut()
        .filter_map(|row| row["fact"].get_mut("participant"))
        .find(|p| p.get("object").is_some())
        .unwrap();
    let handle = participant["object"].as_str().unwrap().to_owned();
    participant["copy"] = json!({"kind":"face_down", "origin":FaceDown::Listed(0)});
    projection["public_grants"] = json!({"0": {"zone": Zone::Exile, "timestamp": 1, "rank": 2}});
    projection["battlefield"][handle]["copy"] = json!({
        "kind":"card", "key":{"card":"origin","face":"back"},
        "gained":[{"key":{"card":"grantor"},"location":{"kind":"activated","index":0}}],
        "changes":[{"copy":"fixed","change":{"change":"add_types","kinds":["artifact"]}}]
    });
    let raw = [
        sh::format_projection_capture(),
        block,
        canonical(&jval::<SearchCaptureData>(sample)).unwrap(),
        sh::format_completion_capture(),
    ];
    let s = raw.map(|wire| {
        let mut v: Value = j(&wire);
        let bf = v["projection"]["battlefield"].as_object_mut().unwrap();
        assert!(!bf.is_empty());
        *bf = std::mem::take(bf)
            .into_values()
            .enumerate()
            .map(|(i, f)| (i.to_string(), f))
            .collect();
        canonical(&v).unwrap()
    });
    check("capture", CAPTURE_VERSION, &s);
}

#[test]
fn sdk_3_snapshot_rejects_missing_or_malformed_graveyard_membership() {
    let g = suspended_cast_order();
    let prep = g.prepared.as_ref().clone();
    let mut m = snap(&g);
    m["state"]
        .as_object_mut()
        .unwrap()
        .remove("graveyards")
        .unwrap();
    assert!(Game::restore(prep.clone(), &canonical(&m).unwrap()).is_err());
    let top = *g.state.rules.graveyards[0].last().unwrap();
    for (seat, pile) in [(0, vec![]), (0, vec![top, top]), (1, vec![top])] {
        let mut s = g.fork();
        s.state.rules.graveyards[seat] = pile;
        assert!(Game::restore(prep.clone(), &s.snapshot().unwrap()).is_err());
    }
}

#[test]
fn snapshot_rejects_noncanonical_numeric_map_keys() {
    let g = Game::new(actions_scenario());
    let prep = g.prepared.as_ref().clone();
    let base = snap(&g);
    Game::restore(prep.clone(), &jstr(&base)).unwrap();
    for (src, keep, bad) in [
        ("1", false, "01"),
        ("1", true, "01"),
        ("1", false, "+1"),
        ("1", false, " 1"),
        ("1", false, "1 "),
        ("0", false, "-0"),
    ] {
        let mut m = base.clone();
        let libs = m["state"]["libraries"].as_object_mut().unwrap();
        let entry = if keep {
            libs[src].clone()
        } else {
            libs.remove(src).unwrap()
        };
        libs.insert(bad.into(), entry);
        assert!(Game::restore(prep.clone(), &jstr(&m)).is_err(), "{bad}");
    }
}

pub(super) fn actions_scenario() -> Prepared {
    FixtureCatalog::Action.admit(ScenarioConfig::actions())
}
pub(super) fn cast_edict(p: Prepared) -> Game {
    cast_edict_at(p, vec![PlayerId(1)])
}
pub(super) fn cast_edict_at(p: Prepared, targets: Vec<PlayerId>) -> Game {
    let mut g = Game::new(p);
    let d = g.req();
    g.reply(&d, d.cast(CardId(4)));
    let d = g.req();
    g.reply(&d, d.player_targets(targets));
    for land in [2, 3] {
        act_mana_pay(&mut g, land);
    }
    ans(&mut g, finish_pay(true));
    let d = g.req();
    let Shape::Pay { pool, cost, .. } = &d.shape else {
        panic!("no payment")
    };
    let pay = pool.spend(cost).unwrap();
    ans(&mut g, Answer::Pay { pay });
    pass_round(&mut g);
    g
}

fn mid_resolution() -> Game {
    let mut g = cast_edict(actions_scenario());
    let d = g.req();
    assert_eq!((d.player, d.reason), (PlayerId(1), Reason::Sacrifice));
    assert!(matches!(g.state.rules.frame, Frame::Kernel { .. }));
    assert_restorable(&g);
    g
}

fn suspended_battlefield_entry() -> Game {
    let raw = r#"{"functioning_zone":"battlefield","effect":{"pay_life_or_enter_tapped":{"amount":"2"}}}"#;
    let mut g = g4(add_sa(W, "Forest", raw), "Forest", "", "Forest");
    play_land(&mut g, 0);
    assert_eq!(g.req().reason, Reason::OptionalEffect);
    g
}

#[test]
fn suspended_land_play_rejects_rehashed_tampering() {
    let g = suspended_battlefield_entry();
    let (raw, prep, obj) = (g.snapshot().unwrap(), g.prepared.as_ref(), g.obj(0));
    Game::restore(prep.clone(), &raw).unwrap();
    let orig = "invalid suspended land play origin";
    let bad = "invalid suspended land play: invalid or unsupported land play";
    let tmg = "invalid suspended land play: land play requires";
    let cau = "invalid suspended battlefield entry cause";
    for (k, exp) in [
        ("controller", orig),
        ("zone", bad),
        ("cause", cau),
        ("decision_id", orig),
        ("resume", orig),
        ("timing", tmg),
        ("allowance", bad),
    ] {
        let forged = rehash_snap(&raw, |f| {
            let mut fr = json!(&f.state.rules.frame);
            match k {
                "controller" => fr["entry"]["controller"] = json!(1),
                "zone" => f.state.rules.objects.get_mut(&obj.card).unwrap().zone = Zone::Exile,
                "cause" => fr["entry"]["cause"] = json!(BatchCause::Fixture),
                "decision_id" => fr["entry"]["cause"]["decision_id"] = u64::MAX.into(),
                "resume" => f.state.rules.frames[0] = Frame::Transition,
                "timing" => {
                    f.state.rules.turn.step = TurnStep::Upkeep;
                    f.state.rules.turn.schedule = PhaseSchedule::printed_at(TurnStep::Upkeep);
                }
                "allowance" => f.state.rules.turn.lands_played = 1,
                _ => unreachable!(),
            }
            f.state.rules.frame = jval(fr);
        });
        let err = Game::restore(prep.clone(), &forged).err().unwrap();
        assert!(err.starts_with(exp), "{k}");
    }
}

fn qty_repl_cat() -> Catalog {
    let mut cat = W.get().clone();
    let add = r#"{"effect":{"rule":{"rule":{"replacement":{"change":{"change":{"amount":"1","operation":"add"},"instead":"amount"},"event":{"counter":{"counter":"plus_one_plus_one"},"event":"put_counters","on":{"permanents":{"filter":[{"atom":"type","kind":"creature"}],"scope":"matching"}},"origin":"any"}},"rule":"replacement"}}},"functioning_zone":"battlefield"}"#;
    let mul = r#"{"effect":{"rule":{"rule":{"replacement":{"change":{"change":{"factor":"2","operation":"multiply"},"instead":"amount"},"event":{"counter":{"counter":"plus_one_plus_one"},"event":"put_counters","on":{"permanents":{"filter":[{"atom":"type","kind":"creature"}],"scope":"matching"}},"origin":"any"}},"rule":"replacement"}}},"functioning_zone":"battlefield"}"#;
    patch_def(&mut cat, "Darksteel Relic", |d| {
        d.static_abilities = vec![j(add)]
    });
    patch_def(&mut cat, "Forest", |d| d.static_abilities = vec![j(mul)]);
    cat
}

fn suspended_declaration(block: bool) -> Game {
    let raw = if block {
        r#"{"effect":{"rule":{"rule":{"affects":{"subject":"live","scope":{"filter":[{"atom":"type","kind":"creature"}],"scope":"matching"}},"rule":"combat","rules":[{"combat":"declare","act":"block","other":{"kind":"any"},"says":{"says":"price","mana":{"colored":[],"generic":"0"},"hybrid_mana":[{"colors":["W","pay_two_life"]}]}}]}}},"functioning_zone":"battlefield"}"#
    } else {
        r#"{"effect":{"rule":{"rule":{"affects":{"subject":"live","scope":{"filter":[{"atom":"type","kind":"creature"},{"atom":"tapped"}],"scope":"matching"}},"rule":"combat","rules":[{"combat":"declare","act":"attack","other":{"kind":"defender","player":{"player":"is","who":{"ref":"controller","role":"static_controller"}}},"says":{"says":"price","mana":{"colored":[],"generic":"1"}}}]}}},"functioning_zone":"battlefield"}"#
    };
    let cat = add_sa(W, "Darksteel Relic", raw);
    let bf = "0:Grizzly Bears;0:Plains;1:Darksteel Relic;1:Grizzly Bears";
    let p = step_p(cat, TurnStep::BeginningCombat, bf, Some(("Plains", 2)));
    let mut g = Game::new(p);
    let atk = g.obj(0);
    let d = pass_to(&mut g, Reason::Attackers);
    let a = d.attack(vec![(atk, PlayerId(1))]);
    g.reply(&d, a);
    if block {
        let d = pass_to(&mut g, Reason::Blockers);
        g.reply(&d, d.block(vec![(g.obj(3), atk)]));
        assert_eq!(req1(&mut g).reason, Reason::ManaCostChoices);
    } else {
        assert!(matches!(req1(&mut g).shape, Shape::Pay { cost, .. } if cost.generic == 1.into()));
    }
    assert!(g.current(atk).unwrap().tapped);
    g
}

#[test]
fn attack_payment_restore_authenticates_declaration_taps() {
    let g = suspended_declaration(false);
    let (raw, prep) = (g.snapshot().unwrap(), g.prepared.as_ref());
    Game::restore(prep.clone(), &raw).unwrap();
    let forge = |rep: Vec<ObjectId>| {
        rehash_json(&raw, |f| {
            let t = &mut f["state"]["frame"]["payment"]["purpose"]["chosen"]["declaration_taps"];
            assert_eq!(*t, json!([g.obj(0)]));
            *t = json!(rep);
        })
    };
    let (f1, f2) = (forge(vec![g.obj(1)]), forge(vec![]));
    chk_err(
        Game::read_snapshot(prep.clone(), &f1),
        "attack payment declaration taps invariant",
    );
    chk_err(
        Game::restore(prep.clone(), &f2),
        "not reachable from this scenario",
    );
}

#[test]
fn block_history_restore_authenticates_relations() {
    let g = crate::search_work::search::shared_history_tests::block_history_shape();
    let (raw, prep) = (g.snapshot().unwrap(), g.prepared.as_ref());
    Game::restore(prep.clone(), &raw).unwrap();
    let forge = |change: fn(&mut Vec<Value>)| {
        rehash_json(&raw, |f| {
            let recs = f["state"]["history"]["records"].as_array_mut().unwrap();
            let b = recs
                .iter_mut()
                .find_map(|r| r.get_mut("fact")?.get_mut("counterparts")?.as_array_mut())
                .unwrap();
            assert_eq!(b.len(), 2);
            change(b);
        })
    };
    for f in [forge(Vec::clear), forge(|x| x.push(x[0].clone()))] {
        chk_err(
            Game::read_snapshot(prep.clone(), &f),
            "history occurrence invariant",
        );
    }
    let f2 = forge(|x| {
        assert_eq!(x[0]["characteristics"]["legendary"], true);
        x[0]["characteristics"]["legendary"] = false.into();
    });
    chk_err(
        Game::read_snapshot(prep.clone(), &f2),
        "changed printed identity",
    );
    let f3 = forge(|x| x.truncate(1));
    Game::read_snapshot(prep.clone(), &f3).unwrap();
    chk_err(
        Game::restore(prep.clone(), &f3),
        "not reachable from this scenario",
    );
}

fn finish_sac_order(g: &mut Game, bears: ObjectId, save_mid: Option<&mut Vec<Game>>) {
    assert_eq!(req1(g).reason, Reason::SacrificeCost);
    Driver::pick_object(g, bears);
    assert_eq!(req1(g).reason, Reason::OrderCosts);
    pick_req(g, &Candidate::CostTerm { order: vec![1, 0] });
    if let Some(out) = save_mid {
        out.push(g.fork());
    }
    assert!(matches!(req1(g).reason, Reason::Replacement { .. }));
    assert_restorable(g);
}

fn creature_sacrifice() -> CostTerm {
    CostTerm::Things(Things::new(
        Act::Sacrifice,
        mtg_contracts::kir::Pred::creatures(),
        1,
    ))
}

/// "Remove any number of `kind` counters from this."
fn any_removed(kind: &str) -> CostTerm {
    CostTerm::Counters {
        put: false,
        on: On::The(mtg_contracts::kir::Ref::Source),
        kind: mtg_contracts::kir::CounterPick::Named(j(kind)),
        n: CostN::Any,
    }
}

fn with_term(cost: &Cost, term: CostTerm) -> Price {
    let mut terms = cost.terms.clone();
    terms.push(term);
    Cost::of(cost.mana.clone(), terms).into()
}

fn suspended_cast_order() -> Game {
    let mut cat = qty_repl_cat();
    let sac = creature_sacrifice();
    patch_def(&mut cat, "Unsummon", |s| {
        let mut extra = CastOption::new(
            None,
            CastRole::Extra {
                required: true,
                repeat: false,
            },
        );
        extra.price = Cost::of(None, vec![sac]).into();
        let mut flashback = CastOption::new(Some(CastKeyword::Flashback), CastRole::Instead);
        let mana = s.characteristics.mana_cost.clone().into();
        flashback.price = Cost::of(Some(mana), vec![CostTerm::Life(CostN::of(3))]).into();
        flashback.opens = vec![CastZone::Graveyard];
        flashback.usable_from = flashback.opens.clone();
        flashback.then = Some(CastDeparture::Exile);
        s.cast_options = vec![extra, flashback];
    });
    let gy = Zone::Graveyard { owner: PlayerId(0) };
    let bf = "0:Grizzly Bears;1:Grizzly Bears;0:Island;0:Darksteel Relic;0:Forest";
    let b = add_bf(
        Board::from_catalog(cat, "fmt").card("Unsummon", 0, 0, gy),
        bf,
        false,
    );
    let mut g = Game::new(b.card("Forest", 0, 0, gy).empty_libraries().prepare());
    let bears = g.obj(1);
    with_sacrifice_replacement(bears, || {
        cast_pay(&mut g, 0, Some(2), &[3]);
        finish_sac_order(&mut g, bears, None);
    });
    g
}

fn stack_target_and_shields() -> Game {
    let mut cat = W.get().clone();
    let shield = kir::Replacement {
        uses: kir::ReplacementUses::Next,
        ..kir::Replacement::regeneration(kir::Scope::one(kir::Ref::target(0)))
    };
    let i0 = json!([{"node": {"do": {"replacement": shield, "until": "end_of_turn", "verb": "install_replacement"}}, "op": "kernel", "source_block": 0}]).to_string();
    let i0 = i0.as_str();
    let i1 = r#"[{"node":{"do":{"verb":"counter","what":{"ref":"target","slot":0}}},"op":"kernel","source_block":0}]"#;
    let sp = [
        ("Unsummon", TargetKind::permanent(Pred::creatures()), i0),
        (
            "Giant Growth",
            TargetKind::stack(StackPlace::SPELLS, Pred::default()),
            i1,
        ),
    ];
    for (name, kind, inst) in sp {
        patch_def(&mut cat, name, |s| {
            let p = s.spell.as_mut().unwrap();
            (p.targets[0].things, p.instructions) = (vec![kind.clone()], j(inst));
        });
    }
    let h = "Unsummon;Unsummon;Unsummon;Giant Growth";
    let mut g = g0(
        cat,
        h,
        "0:Grizzly Bears;0:Forest;0:Island;0:Island;0:Island",
    );
    for c in 0..3 {
        cast_pay(&mut g, c, Some(4), &[6 + c]);
        if c < 2 {
            pass_round(&mut g);
        }
    }
    Driver::cast(&mut g, CardId(3));
    g.req();
    assert_eq!(g.state.rules.effects.len(), 2);
    g
}

#[test]
fn simultaneous_effect_records_may_share_a_timestamp() {
    let mut g = stack_target_and_shields();
    let e = &mut g.state.rules.effects;
    assert!(e[0].timestamp < e[1].timestamp);
    let later = e[1].timestamp;
    e[1].timestamp = e[0].timestamp;
    g.validate_effect_state().unwrap();
    g.state.rules.effects[0].timestamp = later;
    assert_eq!(
        g.validate_effect_state().unwrap_err(),
        "effect creation order invariant"
    );
}

fn saga_chapter() -> Game {
    let mut g = g0(W.get().clone(), "The Birth of Meletis", "0:Plains;0:Plains");
    cast_pay(&mut g, 0, None, &[1, 2]);
    for _ in 0..8 {
        assert_eq!(g.req().reason, Reason::Priority);
        let is_ch = |e: &StackInstance| {
            matches!(
                &e.kind,
                StackKind::Triggered { deed, .. } if deed.is(mtg_contracts::kir::EventAct::CountersPut)
            )
        };
        if g.state.rules.stack.last().is_some_and(is_ch) {
            return g;
        }
        Driver::pass(&mut g);
    }
    panic!("Saga chapter did not reach stack");
}

fn registered_move_capture() -> Game {
    let mc = ManaCost::new(0, vec![Color::G]);
    let cat = edit_def(B, "Grizzly Bears", |b| {
        b.activated
            .push(ActivatedAbility::unearth(0, Cost::mana(mc).into()))
    });
    let gy = Zone::Graveyard { owner: PlayerId(0) };
    let b = Board::from_catalog(cat, "fmt")
        .card("Grizzly Bears", 0, 0, gy)
        .battlefield(0, "Forest");
    let mut g = Game::new(b.libraries("Island", 4).prepare());
    act_ab(&mut g, 0, 0);
    Driver::pay(&mut g, &[1]);
    pass_round(&mut g);
    g.req();
    assert_eq!(g.zone(g.obj(0)), Some(Zone::Battlefield));
    g
}

fn registered_death_watch() -> Game {
    let raw = r#"[{"node":{"delayed":{"ability":{"functioning_zone":"command","condition":{"event":{"pattern":{"event":"happens","act":"dies","what":[{"atom":"is","object":{"ref":"past","of":{"past":"step","id":0},"role":"objects"}}]}}},"program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"amount":{"amount":"fixed","value":"1"},"player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"verb":"draw"}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}},"waits":{"times":"next","until":"end_of_turn"},"take":[{"id":0,"from":{"past":"target","slot":0}}]}},"op":"kernel","source_block":0}]"#;
    let cat = edit_sp(W, "Unsummon", |p| {
        let any = TargetKind::permanent(Pred::default());
        (p.targets[0].things, p.instructions) = (vec![any], j(raw));
    });
    let mut g = g4(cat, "Unsummon", "1:Sol Ring;0:Island", "Island");
    cast_res(&mut g, 0, Some(1), &[2]);
    g.req();
    assert_restorable(&g);
    g
}

#[test]
fn delayed_trigger_rejects_a_lost_taken_entry() {
    let exp = "created trigger took other entries";
    for g in [registered_death_watch(), registered_move_capture()] {
        let forged = rehash_snap(&g.snapshot().unwrap(), |f| {
            let mut rows = json!(&f.state.rules.resolution_triggers);
            let row = &mut rows.as_object_mut().unwrap().values_mut().next().unwrap()[0];
            row["taken"] = json!([]);
            f.state.rules.resolution_triggers = jval(rows);
        });
        chk_err(Game::restore(g.prepared.as_ref().clone(), &forged), exp);
    }
}

fn installed_move_replacement_shape(nested: bool) -> Game {
    let raw = if nested {
        r#"[{"node":{"if":{"condition":{"cond":"satisfies","filter":[{"atom":"type","kind":"artifact"}],"object":{"ref":"target","slot":0}},"then":{"do":{"replacement":{"change":{"instead":"destination","to":{"to":"exile"}},"event":{"event":"move","from":{"zone":"battlefield"},"object":{"filter":[{"atom":"is","object":{"ref":"target","slot":0}}],"scope":"matching"},"to":{"zone":"graveyards"}}},"until":"end_of_turn","verb":"install_replacement"}}}},"op":"kernel","source_block":0}]"#
    } else {
        r#"[{"node":{"do":{"replacement":{"change":{"instead":"destination","to":{"to":"exile"}},"event":{"event":"move","from":{"zone":"battlefield"},"object":{"filter":[{"atom":"is","object":{"ref":"target","slot":0}}],"scope":"matching"},"to":{"zone":"graveyards"}}},"until":"end_of_turn","verb":"install_replacement"}},"op":"kernel","source_block":0}]"#
    };
    let cat = edit_sp(W, "Unsummon", |p| {
        let any = TargetKind::permanent(Pred::default());
        (p.targets[0].things, p.instructions) = (vec![any], j(raw));
    });
    let mut g = g4(cat, "Unsummon", "1:Sol Ring;0:Island", "Island");
    cast_res(&mut g, 0, Some(1), &[2]);
    g.req();
    if nested {
        assert_eq!(
            snap(&g)["state"]["effects"][0]["origin"]["path"],
            json!([0])
        );
    }
    assert_restorable(&g);
    g
}

#[test]
fn nested_installed_move_replacement_restores() {
    installed_move_replacement_shape(true);
}

fn chosen_counter_removal_offer() -> Game {
    let removal = any_removed(r#"{"counter":"lore"}"#);
    let cat = edit_def(W, "The Birth of Meletis", |s| {
        Driver::add_damage_activation(s, 2.into());
        s.activated[0].price = with_term(s.activated[0].cost(), removal);
    });
    let mut g = g_lib(
        cat,
        "The Birth of Meletis",
        "0:Plains;0:Plains",
        Some(("Plains", 8)),
    );
    cast_res(&mut g, 0, None, &[1, 2]);
    g.req();
    act_ab(&mut g, 0, 0);
    assert!(matches!(g.req().reason, Reason::CounterRemovalCost { .. }));
    g
}

fn chosen_mana_counter_removal_offer() -> Game {
    let sa = r#"{"functioning_zone":"battlefield","effect":{"enters_with_counters":{"affects":{"scope":"source"},"kind":{"counter":"named","name":"storage"},"amount":{"amount":"fixed","value":"3"}}}}"#;
    let removal = any_removed(r#"{"counter":"named","name":"storage"}"#);
    let pr = r#"{"options":[[{"colors":{"from":"listed","colors":["G"]},"amount":{"amount":"var","of":{"ref":"past","of":{"past":"cost"},"role":"amount"}},"split":"each"}]]}"#;
    let cat = edit_def(W, "Yavimaya Coast", |l| {
        l.static_abilities.push(j(sa));
        l.mana_abilities.truncate(1);
        l.mana_abilities[0].price = with_term(l.mana_abilities[0].cost(), removal);
        l.mana_abilities[0].production = j(pr);
    });
    let mut b = Board::from_catalog(cat, "fmt")
        .hand(0, "Yavimaya Coast")
        .hand(0, "Grizzly Bears");
    for (s, n) in [(0, "Plains"), (1, "Island"), (2, "Swamp"), (3, "Mountain")] {
        for _ in 0..12 {
            b = b.library_card(n, s);
        }
    }
    let mut g = Game::new(b.prepare());
    play_land(&mut g, 0);
    Driver::cast(&mut g, CardId(1));
    act_mana_pay(&mut g, 0);
    assert!(matches!(g.req().reason, Reason::CounterRemovalCost { .. }));
    g
}

fn suspended_copy_targets(mut mode_samples: Option<&mut Vec<Game>>) -> Game {
    let modal = mode_samples.is_some();
    let trig = r#"{"condition":{"event":{"pattern":{"event":"happens","act":"casts","who":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"what":[{"atom":"is","object":{"ref":"source"}}]}}},"functioning_zone":"stack","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"copier":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"count":{"amount":"difference","minuend":{"amount":"history","query":{"aggregate":{"aggregate":"count"},"event":{"event":"cast","filter":{}},"player":"any","window":"event_prefix"}},"subtrahend":{"amount":"fixed","value":"1"}},"may_retarget":true,"verb":"copy_stack_object","what":{"ref":"event_stack_object"}}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}}"#;
    let oid = "c6f805c0-7d5a-4b31-a6e8-0a0000000000";
    let cat = clone_def("Lightning Bolt", "Copy Source", oid, |cs| {
        if mode_samples.is_some() {
            let sp = SpellProgram::instructions(SpellTiming::Instant);
            let mut mode = cs.spell.replace(sp).unwrap();
            mode.targets[0].mode = Some(0);
            let sb = mode.instructions[0].source_block();
            let sac2 = Things::new(Act::Sacrifice, Default::default(), 2);
            let sac2 = CostTerm::Things(sac2);
            let ms = json!({"source_block": sb, "min": 1, "max": 1, "labels": ["First mode", "Second mode"], "repeat": false, "mode_cost": {"for": "all", "cost": Cost::of(None, vec![sac2])}, "conditional_count": null, "selections": {"1": mode, "2": mode, "3": mode}});
            cs.modal_spell = Some(jval(ms));
        }
        cs.triggered.push(j(trig));
    });
    let h = "Lightning Bolt;Lightning Bolt;Copy Source";
    let bf = "0:Mountain;0:Mountain;0:Mountain";
    let mut g = g_lib(cat, h, bf, Some(("Forest", 3)));
    for c in 0..3 {
        Driver::cast(&mut g, CardId(c));
        if c == 2
            && let Some(out) = mode_samples.take()
        {
            let d = req1(&mut g);
            g.reply(&d, d.mode_answers().remove(&[0][..]).unwrap());
            push_r(out, g.fork());
        }
        let d = req1(&mut g);
        let p1 = TargetEntity::Player {
            player: PlayerId(1),
        };
        g.reply(&d, d.entity_targets(vec![p1]));
        if c == 2 && modal {
            let forged = rehash_snap(&g.snapshot().unwrap(), |f| {
                let pending = f.state.rules.pending.as_mut().unwrap();
                let Reason::Targets { specs } = &mut pending.decision.reason else {
                    panic!("expected the target answer");
                };
                assert_eq!(specs[0].mode.replace(1), Some(0));
            });
            let sha = strict_read::<Snapshot>(&forged).unwrap().state_sha256;
            let prepared = g.prepared.as_ref().clone();
            chk_err(
                Game::restore_committed(prepared, &forged, &sha),
                "target occurrences differ from their program",
            );
        }
        Driver::pay(&mut g, &[c + 3]);
        if c < 2 {
            pass_round(&mut g);
        }
    }
    pass_round(&mut g);
    pick_p(&mut g, 0);
    assert_eq!(req1(&mut g).reason, Reason::ResolveEntityChoice);
    g.validate_state().unwrap();
    g
}

fn mana_and_cost_games() -> (Vec<Game>, Game) {
    let mut out = vec![];
    // Mana riders
    let w = W.get().clone();
    let mut g = g4(w, "Colossal Dreadmaw", "0:Yavimaya Coast", "Forest");
    Driver::cast(&mut g, CardId(0));
    act_mana_pay(&mut g, 1);
    let ability = ManaAbilityIdentity::Printed { index: 1 };
    pick_cand(&mut g, &Candidate::ManaAbility { ability });
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    out.push(g.fork());
    pick_cand(&mut g, &Candidate::Color { color: Color::G });
    push_r(&mut out, g.fork()); // The submitted colour carries the amount in the pending decision.
    while !matches!(&g.state.rules.frame, Frame::SettleBatch { batch } if batch.damage().is_some())
    {
        susp1(&mut g);
    }
    out.push(g.fork());
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    let last_rider = g.fork();
    out.push(g);

    // Granted mana
    let mut sa = 0;
    let grant_sa = r#"{"functioning_zone":"battlefield","effect":{"continuous":{"hold":{"scope":{"scope":"matching","filter":[{"atom":"type","kind":"land"},{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"static_controller"}}}]}},"changes":[{"change":"grant_ability","ability":{"kind":"mana","ability":{"price":[{"terms":["tap"]}],"production":{"options":[[{"colors":{"from":"listed","colors":["W","U","B","R","G"]},"split":"one"}]]},"source_block":0}}}]}}}"#;
    let cat = edit_def(W, "Darksteel Relic", |r| {
        sa = r.static_abilities.len() as u32;
        r.static_abilities.push(j(grant_sa));
    });
    let mut g = g4(cat, "", "0:Darksteel Relic;0:Forest", "Forest");
    act_mana_pay(&mut g, 1);
    let grantor = g.obj(0);
    let grant = GrantedAbilityId::Static {
        grantor,
        static_ability: sa,
        change: 0,
        inner: None,
    };
    let ability = ManaAbilityIdentity::Granted { grant };
    pick_cand(&mut g, &Candidate::ManaAbility { ability });
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    out.push(g);

    // Chosen discard / tap activation costs
    let cat = edit_def(W, "Forest", |f| {
        for (act, zone) in [("discard", "hand"), ("tap", "battlefield")] {
            let ab = format!(
                r#"{{"price":[{{"terms":[{{"things":{{"act":"{act}","n":{{"is":{{"amount":"fixed","value":"1"}}}},"any_of":[{{"filter":[{{"atom":"type","kind":"land"}}],"zone":"{zone}"}}]}}}}]}}],"functioning_zone":"battlefield","program":{{"timing":"instant","functioning_zone":"stack","targets":[],"resolution":"instructions","instructions":[{{"op":"kernel","source_block":0,"node":{{"do":{{"verb":"draw","player":{{"player":"is","who":{{"ref":"controller","role":"ability_controller"}}}},"amount":{{"amount":"fixed","value":"1"}}}}}}}}]}}}}"#
            );
            f.activated.push(j(&ab));
        }
    });
    let b = Board::from_catalog(cat, "fmt")
        .battlefield(0, "Forest")
        .hand(0, "Forest");
    let prep = b.empty_libraries().prepare();
    for (ab, card) in [(0, 1), (1, 0)] {
        let mut g = Game::new(prep.clone());
        act_ab(&mut g, 0, ab);
        assert!(matches!(g.req().reason, Reason::ChosenObjectCost { .. }));
        out.push(g.fork());
        pick_obj(&mut g, card);
        assert_eq!(g.req().reason, Reason::Priority);
        out.push(g);
    }

    // Sol Ring chosen mana tap (2) & sacrifice (1)
    let sol = |act, n| {
        let artifact = j(r#"[{"atom":"type","kind":"artifact"}]"#);
        let things = CostTerm::Things(Things::new(act, artifact, n));
        let cat = edit_def(W, "Sol Ring", |r| {
            r.mana_abilities[0].price = Cost::of(None, vec![things]).into();
            r.mana_abilities[0].production = j(
                r#"{"options":[[{"colors":{"from":"listed","colors":["W","U","B","R","G"]},"split":"one"}]]}"#,
            );
        });
        let mut g = g0(cat, "", "0:Sol Ring;0:Sol Ring");
        act_mana(&mut g, 0);
        g
    };
    let mut g = sol(Act::Tap, 2);
    assert!(matches!(g.req().reason, Reason::ChosenObjectCost { .. }));
    push_r(&mut out, g.fork());
    let picks = vec![vec![0, 1]];
    ans(&mut g, Answer::Pick { picks });
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    push_r(&mut out, g);
    let mut g = sol(Act::Sacrifice, 1);
    assert_eq!(g.req().reason, Reason::SacrificeCost);
    pick_obj(&mut g, 1);
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    push_r(&mut out, g);

    // Activation condition shapes
    let mut cat = W.get().clone();
    let f_ab = r#"{"price":[{"mana":{"base":{"colored":[],"generic":"2"}}}],"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"amount":{"amount":"fixed","value":"1"},"player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"verb":"draw"}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"},"restriction":{"condition":{"cmp":"at_least","cond":"compare","left":{"amount":"count","set":{"filter":[{"atom":"type","kind":"land"},{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}],"set":"matching","zone":{"zone":"battlefield"}}},"right":{"amount":"fixed","value":"1"}}}}"#;
    let s_cond = r#"{"cmp":"at_least","cond":"compare","left":{"amount":"count","set":{"filter":[{"atom":"type","kind":"artifact"},{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}],"set":"matching","zone":{"zone":"battlefield"}}},"right":{"amount":"fixed","value":"1"}}"#;
    patch_def(&mut cat, "Forest", |d| d.activated.push(j(f_ab)));
    patch_def(&mut cat, "Sol Ring", |d| {
        d.mana_abilities[0].condition = Some(j(s_cond))
    });
    let mut g = g_lib(cat, "", "0:Forest;0:Sol Ring", Some(("Forest", 2)));
    let a = Action::ActivateMana { object: g.obj(1) };
    act_ab(&mut g, 0, 0);
    let source = g.req().index(&Candidate::Action { action: a }).unwrap();
    let pay = PayAnswer::activate(source);
    ans(&mut g, Answer::Pay { pay });
    g.req();
    out.push(g.fork());
    Driver::pay(&mut g, &[]);
    assert_eq!(g.req().reason, Reason::Priority);
    out.push(g);

    // Mana replacements + repeated mana + restricted mana + triggered mana
    let mc = r#"{"cmp":"at_least","cond":"compare","left":{"amount":"count","set":{"filter":[{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}],"set":"matching","zone":{"zone":"battlefield"}}},"right":{"amount":"fixed","value":"1"}}"#;
    for condition in [mtg_contracts::kir::Cond::lands_played(), j(mc)] {
        let cat = edit_def(W, "Gilded Lotus", |l| {
            let replaced = &mut l.mana_abilities[0].production;
            let production = std::mem::replace(replaced, ManaProduction::any_color());
            replaced.instead = Some(Box::new(ManaInstead {
                condition,
                production,
            }));
        });
        let mut g = g0(cat, "", "0:Gilded Lotus");
        act_mana_pay(&mut g, 0);
        assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
        push_r(&mut out, g);
    }
    let rep_p = r#"{"options":[[{"colors":{"from":"listed","colors":["C"]},"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[]}},"split":"each"}]]}"#;
    let cat = edit_def(W, "Sol Ring", |r| {
        let taps = r.mana_abilities[0].cost().terms.clone();
        r.mana_abilities[0].price = Cost::of(Some(ManaCost::new(1, vec![]).into()), taps).into();
        r.mana_abilities[0].production = j(rep_p);
    });
    let mut g = g0(cat, "", "0:Sol Ring;0:Forest");
    act_mana_pay(&mut g, 0);
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    push_r(&mut out, g);

    let rest_r = r#"{"on_spend":{"effect":"cannot_be_countered","spell":[{"atom":"supertype","supertype":"legendary"}]},"permit":[{"filter":[{"alternatives":[[{"atom":"type","kind":"sorcery"}],[{"atom":"supertype","supertype":"legendary"}]],"atom":"any_of"}],"purchase":"spell"},{"battlefield":true,"purchase":"activation","source":[{"atom":"type","kind":"artifact"}]}]}"#;
    let cat = edit_def(W, "Llanowar Elves", |p| {
        p.mana_abilities[0].spend_restriction = Some(j(rest_r))
    });
    let mut g = g4(cat, "", "0:Llanowar Elves", "Forest");
    act_mana(&mut g, 0);
    g.req();
    push_r(&mut out, g);

    let trigs = r#"[{"condition":{"event":{"once_each_turn":true,"pattern":{"event":"happens","act":"taps_for_mana","what":[{"atom":"type","kind":"land"}],"who":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"production":{"options":[[{"colors":{"from":"listed","colors":["G"]},"split":"each"}]]},"verb":"add_mana"}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}},{"condition":{"event":{"pattern":{"event":"happens","act":"taps_for_mana","what":[{"atom":"type","kind":"land"}],"who":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"production":{"options":[[{"colors":{"from":"listed","colors":["W","U","B","R","G"]},"split":"one"}]]},"verb":"add_mana"}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}}]"#;
    let cat = edit_def(W, "Darksteel Relic", |r| {
        r.triggered.extend(j::<Vec<TriggeredAbility>>(trigs))
    });
    let b0 = Board::from_catalog(cat, "fmt");
    let b = add_bf(b0, "0:Darksteel Relic;0:Forest", false);
    let mut g = Game::new(b.hand(0, "Grizzly Bears").libraries("Forest", 4).prepare());
    Driver::cast(&mut g, CardId(2));
    act_mana_pay(&mut g, 1);
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    push_r(&mut out, g);

    // Chosen counter removal (ability + mana)
    let mut g = chosen_counter_removal_offer();
    push_r(&mut out, g.fork());
    ans(&mut g, Answer::Number { value: 1.into() });
    let tgt = g.req();
    push_r(&mut out, g.fork());
    let p1 = TargetEntity::Player {
        player: PlayerId(1),
    };
    g.reply(&tgt, tgt.entity_targets(vec![p1]));
    assert_eq!(g.req().reason, Reason::Priority);
    push_r(&mut out, g);
    let mut g = chosen_mana_counter_removal_offer();
    push_r(&mut out, g.fork());
    ans(&mut g, Answer::Number { value: 2.into() });
    g.req();
    push_r(&mut out, g.fork());
    pick0(&mut g);
    assert!(matches!(g.req().shape, Shape::Pay { .. }));
    push_r(&mut out, g);

    (out, last_rider)
}

fn spell_and_combat_games() -> (Vec<Game>, Game) {
    let mut out = vec![];
    // Proliferate
    let energy = r#"{"op":"kernel","source_block":0,"node":{"do":{"verb":"give_counters","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"counter":"energy","amount":{"amount":"fixed","value":"2"}}}}"#;
    let cat = edit_sp(B, "Unsummon", |p| {
        (p.targets, p.instructions) = (vec![], vec![j(energy), j(PROLIFERATE)])
    });
    let mut g = g0(cat, "Unsummon", "0:Island");
    cast_res(&mut g, 0, None, &[1]);
    assert_eq!(g.req().reason, Reason::ResolveEntityChoice);
    out.push(g);

    // CR 608.2d. A resolving spell's color question.
    let mana = r#"{"op":"kernel","source_block":0,"node":{"do":{"verb":"add_mana","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"production":{"options":[[{"colors":{"from":"listed","colors":["B","G"]},"amount":{"amount":"fixed","value":"2"},"split":"combination"}]]}}}}"#;
    let cat = edit_sp(B, "Unsummon", |p| {
        (p.targets, p.instructions) = (vec![], vec![j(mana)])
    });
    let mut g = g0(cat, "Unsummon", "0:Island");
    cast_res(&mut g, 0, None, &[1]);
    g.req();
    push_r(&mut out, g);

    // CR 107.14. Suspended scalar offer and the paid mana output choice.
    let award = j::<Value>(energy);
    let one = json!({"amount":"fixed","value":"1"});
    let term = json!({"player":{"kind":"energy","n":{"is":one}}});
    let you = &award["node"]["do"]["player"];
    let payment = json!({"op":"kernel","source_block":0,"node":{"seq":[
        {"keep":{"id":0,"node":{"pay":{
            "who":you, "price":[{"terms":[term]}]
        }}}},
        {"if":{"condition":{"cond":"past","of":{"past":"step","id":0},"is":"accepted"},
            "then":{"do":{"verb":"draw","player":you,"amount":one}}}}
    ]}});
    let mut cat = edit_sp(W, "Unsummon", |p| {
        (p.targets, p.instructions) = (vec![], vec![j(energy), jval(payment)]);
    });
    patch_def(&mut cat, "Sol Ring", |r| {
        let ability = &mut r.mana_abilities[0];
        ability.price = with_term(ability.cost(), jval(term));
        ability.production = mtg_contracts::ManaProduction::any_color();
    });
    let mut g = g4(cat, "Unsummon", "0:Island;0:Sol Ring", "Forest");
    cast_res(&mut g, 0, None, &[1]);
    assert_eq!(g.req().reason, Reason::OptionalEffect);
    out.push(g.fork());
    g.answer_optional(false);
    act_mana(&mut g, 2);
    assert!(matches!(g.req().reason, Reason::ManaColor { .. }));
    out.push(g);

    // Activation orders (ability & mana)
    let mut cat = qty_repl_cat();
    let act_ab_j = r#"{"price":[{}],"functioning_zone":"battlefield","program":{"timing":"instant","functioning_zone":"stack","targets":[],"resolution":"instructions","instructions":[{"op":"kernel","source_block":0,"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"amount":{"amount":"fixed","value":"1"}}}}]}}"#;
    patch_def(&mut cat, "Sol Ring", |r| {
        let mut ab: ActivatedAbility = j(act_ab_j);
        ab.price = Cost::of(None, vec![CostTerm::Tap, creature_sacrifice()]).into();
        r.mana_abilities[0].price = ab.price.clone();
        r.activated.push(ab);
    });
    let bf = "0:Sol Ring;0:Grizzly Bears;0:Darksteel Relic;0:Forest";
    let prep = g0(cat, "", bf).prepared.as_ref().clone();
    for mana in [false, true] {
        let mut g = Game::new(prep.clone());
        let bears = g.obj(1);
        with_sacrifice_replacement(bears, || {
            if mana {
                act_mana(&mut g, 0)
            } else {
                act_ab(&mut g, 0, 0)
            };
            finish_sac_order(&mut g, bears, Some(&mut out));
            out.push(g);
        });
    }

    // Replacement order
    let mut cat = qty_repl_cat();
    patch_def(&mut cat, "Unsummon", |s| {
        let p = s.spell.as_mut().unwrap();
        (p.targets, p.instructions) = (vec![], vec![j(PROLIFERATE)]);
    });
    let bf = "0:Island;0:Grizzly Bears;0:Darksteel Relic;0:Forest;2:Grizzly Bears";
    let b0 = Board::from_catalog(cat, "fmt").hand(0, "Unsummon");
    let gy2 = Zone::Graveyard { owner: PlayerId(2) };
    let b = add_bf(b0, bf, false)
        .hand(2, "Forest")
        .card("Forest", 2, 2, gy2);
    let mut g = Game::with_trace(b.empty_libraries().prepare(), TraceMode::Detailed);
    let bears = g.obj(2);
    g.state
        .rules
        .objects
        .get_mut(&bears.card)
        .unwrap()
        .plus_one_counters = 1.into();
    cast_res(&mut g, 0, None, &[1]);
    pick_obj(&mut g, 2);
    let (d, repl0) = (g.req(), g.fork());
    let mut reb = repl0.fork();
    reb.concede(PlayerId(2)).unwrap();
    susp1(&mut reb);
    let offered = replacement_from(&d, g.obj(3)).unwrap();
    g.reply(&d, d.pick_one(offered).unwrap());
    let acc = g.fork();
    g.req();
    assert_eq!(g.current(bears).unwrap().plus_one_counters, 5.into());
    out.extend([repl0.fork(), reb, acc, g]);

    // Commander move + pending stack target + assist casts + per-counter entry
    let mut g = Game::new(FixtureCatalog::Action.admit(ScenarioConfig::command_casting()));
    cast_pay(&mut g, 0, None, &[1]);
    for _ in 0..5 {
        Driver::pass(&mut g);
    }
    Driver::cast(&mut g, CardId(7));
    let a = g.next_test_decision().targets(vec![g.obj(0)]);
    ans(&mut g, a);
    Driver::pay(&mut g, &[6]);
    pass_round(&mut g);
    assert!(matches!(g.req().reason, Reason::CommanderReturn { .. }));
    out.push(g);

    let mut g = stack_target_and_shields();
    pick0(&mut g);
    out.push(g);

    for convoke in [false, true] {
        let cat = edit_def(W, "Sol Ring", |r| {
            if convoke {
                r.convoke = true
            } else {
                r.delve = true
            }
        });
        let b = Board::from_catalog(cat, "fmt").hand(0, "Sol Ring");
        let gy = Zone::Graveyard { owner: PlayerId(0) };
        let b = if convoke {
            b.battlefield(0, "Grizzly Bears")
        } else {
            b.card("Island", 0, 0, gy)
        };
        let mut g = Game::new(b.libraries("Island", 2).prepare());
        Driver::cast(&mut g, CardId(0));
        // Save each side of a reservation, including its pending answer.
        let d = g.req();
        let candidate = d.index(&Candidate::Object { object: g.obj(1) }).unwrap();
        let tap = |picks| Answer::Pay {
            pay: PayAnswer::Tap { picks },
        };
        g.reply(
            &d,
            tap(vec![TapPick {
                candidate,
                pay: None,
            }]),
        );
        push_r(&mut out, g.fork());
        let mut cleared = g.fork();
        ans(&mut cleared, tap(vec![]));
        push_r(&mut out, cleared);
        ans(&mut g, finish_pay(true));
        g.req();
        out.push(g);
    }

    let mut cat = W.get().clone();
    let d = cat
        .definitions
        .iter()
        .find(|d| d.name == "The Birth of Meletis");
    let mut trig = d.unwrap().triggered[0].clone();
    let cp = r#"{"event":{"pattern":{"event":"happens","act":"counters_put","what":[],"detail":{"detail":"counter","which":{"named":{"counter":"lore"}},"each":true}}}}"#;
    (trig.chapter, trig.condition) = (None, j(cp));
    patch_def(&mut cat, "Sol Ring", |w| w.triggered.push(trig));
    let mut g = g0(cat, "The Birth of Meletis", "0:Plains;0:Plains;0:Sol Ring");
    cast_pay(&mut g, 0, None, &[1, 2]);
    let _ = pass_to(&mut g, Reason::OrderTriggers);
    push_r(&mut out, g);

    // Repeatable kicker + targetless overload + dash permanent completion
    let kick = r#"{"keyword":"kicker","label":"Kicker","role":{"extra":{"repeat":true}},"price":[{"mana":{"base":{"generic":"1","colored":[]}}}]}"#;
    let cat = edit_def(B, "Grizzly Bears", |b| b.cast_options.push(j(kick)));
    let forests = "0:Forest;0:Forest;0:Forest;0:Forest";
    let mut g = g4(cat, "Grizzly Bears", forests, "Forest");
    Driver::cast(&mut g, CardId(0));
    let d = g.req();
    out.push(g.fork());
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![0, 0]],
        },
    );
    g.req();
    out.push(g);

    let ov_i = r#"[{"node":{"do":{"to":{"to":"owner_hand"},"verb":"move","what":{"filter":[{"atom":"type","kind":"creature"}],"set":"matching","zone":{"zone":"battlefield"}}}},"op":"kernel","source_block":0}]"#;
    let cat = edit_def(B, "Unsummon", |s| {
        let mut alt = s.spell.clone().unwrap();
        (alt.targets, alt.instructions) = (vec![], j(ov_i));
        let mut overload = CastOption::new(Some(CastKeyword::Overload), CastRole::Instead);
        overload.price = Cost::mana(ManaCost::new(2, vec![Color::U])).into();
        overload.becomes = Some(CastForm::Program(Box::new(alt)));
        s.cast_options.push(overload);
    });
    let mut g = g4(cat, "Unsummon", "", "Island");
    Driver::cast(&mut g, CardId(0));
    // Without a creature the only legal announcement is overload.
    assert!(matches!(g.req().reason, Reason::Mana { .. }));
    push_r(&mut out, g);

    let dash = r#"{"keyword":"dash","label":"Dash","role":"instead","price":[{"mana":{"base":{"generic":"0","colored":["G"]}}}],"completion":{"delayed":{"delayed":{"ability":{"functioning_zone":"command","condition":{"event":{"pattern":{"event":"happens","act":"step_begins","who":{"player":"each_player"},"detail":{"detail":"step","step":"end"}}}},"program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"to":{"to":"owner_hand"},"verb":"move","what":{"set":"past","of":{"past":"step","id":0}}}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}},"waits":{"times":"next"},"take":[{"id":0,"from":{"past":"next","of":"resolving"}}]}},"grant_haste":true}}"#;
    let cat = edit_def(B, "Grizzly Bears", |b| b.cast_options.push(j(dash)));
    let mut g = g4(cat, "Grizzly Bears", "0:Forest", "Island");
    Driver::cast(&mut g, CardId(0));
    ans(&mut g, pass_pick());
    g.req();
    Driver::pay(&mut g, &[1]);
    for _ in 0..8 {
        g.req();
        if g.zone(g.obj(0)) == Some(Zone::Battlefield) {
            break;
        }
        Driver::pass(&mut g);
    }
    assert_eq!(g.zone(g.obj(0)), Some(Zone::Battlefield));
    out.push(g);

    // Exile capture + event capture + copied mode cost + token copy entry
    let ex_i = r#"[{"node":{"keep":{"id":0,"node":{"do":{"to":{"to":"exile"},"verb":"move","what":{"object":{"ref":"target","slot":0},"set":"one"}}}}},"op":"kernel","source_block":0},{"node":{"delayed":{"ability":{"functioning_zone":"command","condition":{"event":{"pattern":{"event":"happens","act":"step_begins","who":{"player":"each_player"},"detail":{"detail":"step","step":"end"}}}},"program":{"functioning_zone":"stack","instructions":[{"node":{"for_each":{"body":{"do":{"to":{"controller":{"object":{"id":0,"ref":"bound_var"},"player":"owner_of"},"to":"battlefield"},"verb":"move","what":{"object":{"id":0,"ref":"bound_var"},"set":"one"}}},"over":{"over":"objects","set":{"set":"past","of":{"past":"step","id":0}}},"var":0}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}},"waits":{"times":"next"},"take":[{"id":0,"from":{"past":"step","id":0}}]}},"op":"kernel","source_block":0}]"#;
    let cat = edit_sp(W, "Unsummon", |p| p.instructions = j(ex_i));
    let mut g = g4(cat, "Unsummon", "1:Grizzly Bears;0:Island", "Island");
    cast_res(&mut g, 0, Some(1), &[2]);
    g.req();
    assert_eq!(g.zone(g.obj(1)), Some(Zone::Exile));
    out.push(g);

    let ev_t = r#"{"condition":{"event":{"pattern":{"event":"happens","act":"deals_damage","what":[{"atom":"is","object":{"ref":"source"}}],"other":{"thing":[{"atom":"type","kind":"creature"}]},"detail":{"detail":"damage","kind":"combat"}}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"delayed":{"ability":{"functioning_zone":"command","condition":{"event":{"pattern":{"event":"happens","act":"step_begins","who":{"player":"each_player"},"detail":{"detail":"step","step":"end_of_combat"}}}},"program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"verb":"destroy","what":{"set":"past","of":{"past":"step","id":0}}}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}},"waits":{"times":"next"},"take":[{"id":0,"from":{"past":"event","role":"other"}}]}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}}"#;
    let cat = edit_def(W, "Grizzly Bears", |s| s.triggered.push(j(ev_t)));
    let bf = "0:Grizzly Bears;1:Colossal Dreadmaw";
    let p = step_p(cat, TurnStep::BeginningCombat, bf, Some(("Island", 4)));
    let mut g = Game::new(p);
    let (atk, blk) = (g.obj(0), g.obj(1));
    for _ in 0..64 {
        let d = g.req();
        if !g.state.rules.resolution_triggers.is_empty() {
            break;
        }
        let a = match d.reason {
            Reason::Priority => d.pass(),
            Reason::Attackers => d.attack(vec![(atk, PlayerId(1))]),
            Reason::Blockers => d.block(vec![(blk, atk)]),
            r => panic!("unexpected {r:?}"),
        };
        g.reply(&d, a);
    }
    assert!(!g.state.rules.resolution_triggers.is_empty());
    push_r(&mut out, g);

    let mut g = suspended_copy_targets(Some(&mut out));
    pick_p(&mut g, 0);
    assert_eq!(req1(&mut g).reason, Reason::Priority);
    let src_c = g.state.rules.stack.last().unwrap().source.unwrap().card;
    let ms = g.definition(src_c).unwrap().modal_spell.as_ref();
    let mc = ms.unwrap().mode_cost.as_ref().unwrap();
    assert!(
        matches!(mc, ModeCost::All { cost } if cost.terms.len() == 1 && cost.terms.things().is_some())
    );
    push_r(&mut out, g);

    let mut cat = W.get().clone();
    let shock = r#"{"functioning_zone":"battlefield","effect":{"pay_life_or_enter_tapped":{"amount":"2"}}}"#;
    let cp_t = r#"[{"slot":0,"selection_id":"line:0:7","chooser":"controller","stage":"announcement","things":[{"place":{"at":"battlefield"},"is":[{"atom":"type","kind":"land"}]}]}]"#;
    let cp_i = r#"[{"op":"kernel","source_block":0,"node":{"do":{"verb":"create_tokens","controller":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"parts":[{"count":{"amount":"fixed","value":"2"},"token":{"token":"copy","original":{"ref":"target","slot":0}}}]}}}]"#;
    patch_def(&mut cat, "Swamp", |l| l.static_abilities.push(j(shock)));
    patch_def(&mut cat, "Unsummon", |s| {
        let p = s.spell.as_mut().unwrap();
        (p.targets, p.instructions) = (j(cp_t), j(cp_i));
    });
    let mut g = g4(cat, "Unsummon", "0:Island;2:Swamp", "Forest");
    cast_pay(&mut g, 0, Some(2), &[1]);
    let mut asked = 0;
    loop {
        match g.req().reason {
            Reason::Priority if g.state.rules.stack.is_empty() => break,
            Reason::Priority => Driver::pass(&mut g),
            Reason::OptionalEffect => {
                asked += 1;
                push_r(&mut out, g.fork());
                pick_flag(&mut g, Flag::Accept);
            }
            r => panic!("unexpected {r:?}"),
        }
    }
    assert_eq!((asked, g.life(0)), (2, 36.into()));
    push_r(&mut out, g);

    // Turn draw + damage step + member damage step + source grouped damage
    let td_sa = r#"{"effect":{"rule":{"rule":{"replacement":{"change":{"change":{"factor":"2","operation":"multiply"},"instead":"amount"},"event":{"event":"draw_card","player":{"player":"is","who":{"ref":"controller","role":"static_controller"}},"except_first_in_draw_step":false}},"rule":"replacement"}}},"functioning_zone":"battlefield"}"#;
    let draws = add_sa(B, "Grizzly Bears", td_sa);
    let p = step_p(
        draws,
        TurnStep::Upkeep,
        "0:Grizzly Bears",
        Some(("Island", 4)),
    );
    let mut g = Game::with_trace(p, TraceMode::Detailed);
    for _ in 0..64 {
        if matches!(&g.state.rules.frame, Frame::TurnDraw { player: PlayerId(0), remaining } if remaining.originals == 1.into())
        {
            break;
        }
        match g.advance(Budget::new(1)) {
            Advance::AwaitingDecision(_) => Driver::pass(&mut g),
            Advance::Suspended { .. } => {}
            s => panic!("turn draw: {s:?}"),
        }
    }
    out.push(g.fork());
    susp1(&mut g);
    push_r(&mut out, g);

    let mut g = mk_new(
        edit_def(W, "Grizzly Bears", |d| {
            Driver::add_damage_activation(d, 2.into())
        }),
        "0:Grizzly Bears",
    );
    let (src, ab) = (g.obj(0), ActivatedAbilityIdentity::Printed { index: 0 });
    let rec = DamageRecipient::Player {
        player: PlayerId(1),
    };
    Driver::prepare_damage_activation(&mut g, src, ab, rec);
    out.push(g);

    let md_i = r#"{"op":"kernel","source_block":0,"node":{"for_each":{"var":0,"over":{"over":"players","players":{"player":"each_player"}},"body":{"do":{"verb":"damage","source":{"ref":"source"},"hits":[{"to":[{"to":"ref","who":{"ref":"bound_var","id":0}}],"amount":{"amount":"fraction","of":{"amount":"life_of","player":{"player":"is","who":{"ref":"bound_var","id":0}}},"divisor":2}}]}}}}}"#;
    let cat = edit_def(W, "Grizzly Bears", |b| {
        Driver::add_damage_activation(b, 2.into());
        let p = &mut b.activated[0].program;
        (p.targets, p.instructions) = (vec![], vec![j(md_i)]);
    });
    let mut g = mk_new(cat, "0:Grizzly Bears");
    act_ab(&mut g, 0, 0);
    pass_round(&mut g);
    let susp = Advance::Suspended {
        required_minimum: 1,
    };
    while g.pending_damage().is_err() {
        assert_eq!(g.advance(Budget::new(1)), susp);
    }
    assert!(g.snapshot().unwrap().contains(r#""members":[0,1,2,3]"#));
    out.push(g);

    let sg_t = r#"{"condition":{"event":{"pattern":{"event":"happens","act":"deals_damage","what":[{"atom":"is","object":{"ref":"source"}}],"together":"source"}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"amount":{"amount":"var","of":{"ref":"event_amount"}},"player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"verb":"gain_life"}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}}"#;
    let cat = edit_def(W, "Grizzly Bears", |s| s.triggered.push(j(sg_t)));
    let mut g = mk_new(cat, "0:Grizzly Bears;1:Grizzly Bears");
    let (source, object) = (g.obj(0), g.obj(1));
    let recs = [
        DamageRecipient::Player {
            player: PlayerId(1),
        },
        DamageRecipient::Permanent { object },
    ];
    let dmg = recs
        .into_iter()
        .map(|recipient| DamageOccurrence {
            source,
            controller: PlayerId(0),
            recipient,
            amount: 1.into(),
        })
        .collect();
    g.commit_combat_damage(dmg).unwrap();
    out.push(g);

    (out, repl0)
}

#[test]
fn snapshot_shape_fingerprint_is_pinned_to_snapshot_version() {
    use super::kernel_control_tests as kc;
    let (mid, entry) = (mid_resolution(), suspended_battlefield_entry());
    let (reps, copy0, mov_cap) = (
        representatives(),
        suspended_copy_targets(None),
        registered_move_capture(),
    );
    let (mc_games, last_rider) = mana_and_cost_games();
    let (sc_games, repl0) = spell_and_combat_games();
    let blk = crate::search_work::search::shared_history_tests::block_history_shape();
    let mut looking = g4(
        add_sa(
            W,
            "Sol Ring",
            r#"{"functioning_zone":"battlefield","effect":{"rule":{"rule":{"rule":"look_permission","audience":"holder","player":{"player":"is","who":{"ref":"controller","role":"static_controller"}}}}}}"#,
        ),
        "Grizzly Bears",
        "0:Sol Ring;0:Forest",
        "Island",
    );
    Driver::cast(&mut looking, CardId(0));
    looking.req();
    assert_restorable(&looking);
    let extra = [
        looking,
        kc::suspended_control(),
        kc::suspended_computed_payment(),
        kc::suspended_counted_draw(),
        kc::suspended_creature_payment(false),
        kc::suspended_creature_payment(true),
        saga_chapter(),
        registered_death_watch(),
        installed_move_replacement_shape(false),
        suspended_declaration(false),
        suspended_declaration(true),
        suspended_cast_order(),
        blk,
    ];
    let mut samples: Vec<String> = [&mid, &entry, &copy0, &mov_cap]
        .into_iter()
        .chain(&reps)
        .chain(&mc_games)
        .chain(&sc_games)
        .map(|g| g.snapshot().unwrap())
        .collect();
    for g in extra.into_iter().chain(kc::suspended_votes()) {
        samples.push(g.snapshot().unwrap());
    }
    let seeds = [
        &mid,
        &entry,
        &reps[0],
        &repl0,
        &copy0,
        &mov_cap,
        &last_rider,
    ];
    samples.extend(synthetic_shapes(seeds));
    for raw in &samples {
        assert_eq!(j::<Value>(raw)["snapshot_version"], SNAPSHOT_VERSION);
    }
    check("snapshot", SNAPSHOT_VERSION, &samples);
}

fn synthetic_shapes([mid, entry_g, rep0, repl0, copy0, mov_cap, rider]: [&Game; 7]) -> Vec<String> {
    let (base, obj) = (snap(mid), mid.obj(0));
    let mut out = vec![];

    // Snapshot a suspended object action, its completion, a paid tap group
    // and the event role on the resulting trigger (CR 701.50, 702.122).
    let mut cat = edit_def(W, "Darksteel Relic", |d| {
        d.characteristics.subtypes = vec!["Vehicle".into()];
        d.characteristics.power = Some(5.into());
        d.characteristics.toughness = Some(5.into());
        let crew = Cost::of(None, vec![CostTerm::Things(Things::crewed_by(3))]);
        d.activated.push(j(r#"{"price":[{}],"functioning_zone":"battlefield","keyword":"crew","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"verb":"continuous","hold":{"what":{"object":{"ref":"source"},"set":"one"},"until":"end_of_turn"},"changes":[{"change":"add_types","kinds":["artifact","creature"]}]}},"op":"kernel","source_block":1}],"resolution":"instructions","targets":[],"timing":"instant"}}"#));
        d.activated.last_mut().unwrap().price = crew.into();
    });
    patch_def(&mut cat, "Grizzly Bears", |d| {
        d.static_abilities.push(j(r#"{"effect":{"rule":{"rule":{"contribution":{"abilities":["crew"],"value":{"amount":"2","value":"power_plus"}},"rule":"cost_contribution"}}},"functioning_zone":"battlefield"}"#));
        d.triggered.push(j(r#"{"condition":{"event":{"pattern":{"event":"happens","act":"enters","what":[{"atom":"is","object":{"ref":"source"}}]}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"perform":{"action":"connives","actor":0,"body":{"seq":[{"do":{"amount":{"amount":"fixed","value":"1"},"player":{"player":"is","who":{"id":0,"ref":"bound_var"}},"verb":"draw"}},{"keep":{"id":1,"node":{"do":{"amount":{"amount":"fixed","value":"1"},"player":{"player":"is","who":{"id":0,"ref":"bound_var"}},"verb":"discard"}}}},{"do":{"parts":[{"amount":{"amount":"count","set":{"set":"past","of":{"past":"step","id":1},"filter":[{"atom":"not","is":[{"atom":"type","kind":"land"}]}]}},"counter":{"named":{"counter":"plus_one_plus_one"}},"on":{"object":{"ref":"event_object","role":"subject"},"set":"one"}}],"verb":"put_counters"}}]},"participant":{"ref":"event_object","role":"subject"}}},"op":"kernel","source_block":0}],"resolution":"instructions","targets":[],"timing":"instant"}}"#));
        d.triggered.push(j(r#"{"condition":{"event":{"pattern":{"event":"happens","act":"becomes_tapped","what":[{"atom":"is","object":{"ref":"source"}}],"other":{"thing":[{"atom":"type","kind":"artifact"},{"atom":"subtype","subtype":"Vehicle"}]},"detail":{"detail":"tap","paid":"crew"}}}},"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"do":{"verb":"continuous","hold":{"what":{"object":{"ref":"event_object","role":"other"},"set":"one"},"until":"end_of_turn"},"changes":[{"change":"power_toughness","power":{"amount":"fixed","value":"1"},"toughness":{"amount":"fixed","value":"1"}}]}},"op":"kernel","source_block":1}],"resolution":"instructions","targets":[],"timing":"instant"}}"#));
    });
    let mut g = g4(
        cat,
        "Grizzly Bears;Grizzly Bears",
        "0:Darksteel Relic;0:Forest;0:Forest",
        "Grizzly Bears",
    );
    cast_res(&mut g, 0, None, &[3, 4]);
    pass_round(&mut g);
    req1(&mut g);
    out.push(g.snapshot().unwrap());
    pick0(&mut g);
    req1(&mut g);
    act_ab(&mut g, 2, 0);
    req1(&mut g);
    out.push(g.snapshot().unwrap());
    pick_obj(&mut g, 0);
    req1(&mut g);
    out.push(g.snapshot().unwrap());

    // CR 122.5: counter-kind choice, suspended credit and signed result.
    let mut cat = qty_repl_cat();
    patch_def(&mut cat, "Darksteel Relic", |d| {
        d.activated.push(j(r#"{"price":[{"mana":{"base":{"colored":[],"generic":"1"}},"terms":["tap"]}],"functioning_zone":"battlefield","program":{"functioning_zone":"stack","instructions":[{"node":{"choose":{"body":{"do":{"amount":{"amount":"fixed","value":"1"},"counter":{"chosen":{"of":{"ref":"answer","of":{"choice":"var","id":0}}}},"from":{"ref":"target","slot":0},"to":{"set":"one","object":{"ref":"target","slot":1}},"verb":"transfer_counters"}},"chooser":{"by":"decision","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}},"domain":{"domain":"value","kind":{"value":"counter_kind","on":{"ref":"target","slot":0}}},"var":0}},"op":"kernel","source_block":1}],"resolution":"instructions","targets":[{"chooser":"controller","things":[{"place":{"at":"battlefield"},"is":[{"atom":"controlled_by","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}]}],"selection_id":"line:1:8","slot":0,"stage":"announcement"},{"distinct_from":[0],"chooser":"controller","things":[{"place":{"at":"battlefield"}}],"selection_id":"line:1:15","slot":1,"stage":"announcement"}],"timing":"main_phase"}}"#))
    });
    let mut g = g4(
        cat,
        "",
        "0:Darksteel Relic;0:Grizzly Bears;0:Forest",
        "Forest",
    );
    let source = g.state.rules.objects.get_mut(&CardId(0)).unwrap();
    source.plus_one_counters = 1.into();
    act_ab(&mut g, 0, 0);
    let d = g.req();
    g.reply(&d, d.targets(vec![g.obj(0), g.obj(1)]));
    Driver::pay(&mut g, &[2]);
    pass_round(&mut g);
    pick0(&mut g);
    out.push(g.snapshot().unwrap());
    pick0(&mut g);
    // Retain each suspended boundary through completion of the mixed batch.
    while matches!(g.advance(Budget::new(1)), Advance::Suspended { .. }) {
        out.push(g.snapshot().unwrap());
    }

    // CR 508.1d: retain the public weights with the attack decision.
    let mut g = Game::new(step_p(
        add_sa(
            W,
            "Darksteel Relic",
            r#"{"functioning_zone":"battlefield","effect":{"rule":{"rule":{"rule":"combat","affects":{"subject":"live","scope":{"scope":"matching","filter":[{"atom":"type","kind":"creature"}]}},"rules":[{"combat":"declare","act":"attack","other":{"kind":"any"},"says":{"says":"together","most":1}}]}}}}"#,
        ),
        TurnStep::BeginningCombat,
        "0:Grizzly Bears;0:Darksteel Relic",
        None,
    ));
    let marks = &mut g.state.rules.objects.get_mut(&CardId(0)).unwrap().marks;
    marks.give(Mark::number(MarkName::Level, 2));
    marks.give(Mark::flag(MarkName::Monstrous));
    marks.give(Mark::by(MarkName::Goaded, PlayerId(1)));
    let d = pass_to(&mut g, Reason::Attackers);
    g.reply(&d, d.attack(vec![(g.obj(0), PlayerId(2))]));
    out.push(g.snapshot().unwrap());

    // CR 611.2c, 400.7: installed class and damage-set replacements.
    let mut moves = snap(&installed_move_replacement_shape(false));
    for subject in [
        json!({"scope":"matching","filter":[{"atom":"type","kind":"creature"}]}),
        json!({"scope":"captured","objects":[obj],"filter":[{"atom":"type","kind":"creature"}]}),
    ] {
        moves["state"]["effects"][0]["kind"]["affects"] = subject;
        out.push(jstr(&moves));
    }

    // CR 508.1d: a resolved attack requirement retains its named seat.
    moves["state"]["effects"][0]["kind"] = json!({
        "effect":"combat", "affects":{"scope":"target","target":obj},
        "rules":[{"combat":"declare","act":"attack","says":{"says":"must"},
            "other":{"kind":"defender","player":{"is":2}}}]
    });
    out.push(jstr(&moves));

    let mut special = base.clone();
    special["state"]["frame"] = json!({"stage":"paying","payment":{
        "purpose":{"for":"action","kind":{"turn_face_up":{"route":"morph"}},"object":obj,
            "price":{"mana":{"base":{"generic":"1","colored":[]}}},"look_tops":[[0,obj]]},
        "payer":0,"stage":"mana","cost":{"mana":{"generic":"1","colored":[]}}
    }});
    chk_fr(&special["state"]["frame"]);
    out.push(jstr(&special));
    // CR 107.4f, 701.40b: an announced Phyrexian symbol on the creature route.
    special["state"]["frame"]["payment"]["purpose"]["kind"] =
        json!({"turn_face_up":{"route":"mana_cost"}});
    special["state"]["frame"]["payment"]["hybrid"] = json!(["pay_two_life"]);
    chk_fr(&special["state"]["frame"]);
    out.push(jstr(&special));

    // Sacrificed mana receipt
    fn visit_ce(v: &mut Value, f: &mut impl FnMut(&mut serde_json::Map<String, Value>)) -> bool {
        match v {
            Value::Object(m) if m.contains_key("cost_events") => {
                f(m);
                true
            }
            Value::Object(m) => m.values_mut().any(|v| visit_ce(v, f)),
            Value::Array(a) => a.iter_mut().any(|v| visit_ce(v, f)),
            _ => false,
        }
    }
    let mut rs = snap(rider);
    let ce = r#"[{"occurrence":{"batch":1,"path":[0]},"member":0}]"#;
    let lg_j = r#"{"records":[{"id":{"actual":{"occurrence":{"batch":1,"path":[0]},"member":0}},"turn":1,"combat":null,"player":0,"fact":{"fact":"life","gain":false,"amount":"2"}}]}"#;
    let mut rc = None;
    assert!(visit_ce(&mut rs["state"], &mut |m| {
        m.insert("cost_events".into(), j(ce));
        m.insert("ledger".into(), j(lg_j));
        rc = Some(jval::<ManaActivationReceipt>(Value::Object(m.clone())));
    }));
    assert_eq!(rc.unwrap().ledger.records.len(), 1);
    out.push(jstr(&rs));

    // Loyalty activation + extra source facts
    let l_ab = r#"{"price":[{"terms":[{"loyalty":{"up":false,"n":{"is":{"amount":"fixed","value":"1"}}}}]}],"functioning_zone":"battlefield","program":{"timing":"main_phase","functioning_zone":"stack","targets":[],"resolution":"instructions","instructions":[{"op":"kernel","source_block":0,"node":{"do":{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"amount":{"amount":"fixed","value":"1"}}}}]}}"#;
    let cat = edit_def(W, "Darksteel Relic", |w| {
        (w.static_abilities, w.keywords) = (vec![], vec![]);
        let l = Some(3.into());
        (w.characteristics.kind, w.characteristics.loyalty) = (CardKind::Planeswalker, l);
        // CR 114.2–4: resolve the loyalty ability to an emblem, then
        // draw so the saved stack and the permitted view name its trigger.
        let mut activation: Value = j(l_ab);
        let mut body = activation["program"].clone();
        body["timing"] = json!("instant");
        body["instructions"][0]["node"]["do"]["verb"] = json!("lose_life");
        let player = body["instructions"][0]["node"]["do"]["player"].clone();
        let trigger = json!({"functioning_zone":"command", "program":body,
            "condition":{"event":{"pattern":{"event":"happens","act":"draws","who":{"player":"each_player"}}}}});
        let rule = mtg_contracts::kir::Rule::PlayerKeywords {
            protection: None,
            player: mtg_contracts::kir::PlayerExpr::static_controller(),
            keywords: vec![mtg_contracts::KeywordAbility::Hexproof],
        };
        let grant = json!({"functioning_zone":"command","effect":{"rule":{"rule":rule}}});
        activation["program"]["instructions"]
            .as_array_mut()
            .unwrap()
            .insert(
                0,
                json!({"op":"kernel","source_block":0,"node":{"do":{"verb":"create_emblem",
                "player":player,"triggered":[trigger],"statics":[grant]}}}),
            );
        w.activated.push(jval(activation));
    });
    let mut lg = g_lib(cat, "", "0:Darksteel Relic", Some(("Forest", 3)));
    let w = lg.obj(0);
    act_ab(&mut lg, 0, 0);
    lg.req();
    let mut ls = snap(&lg);
    let facts = ls["state"]["stack"][0]["source_facts"]
        .as_object_mut()
        .unwrap();
    assert_eq!(facts["loyalty_counters"], "3");
    assert!(!facts.contains_key("loyalty_used_turn"));
    let extra_f = json!({"loyalty_used_turn": 1, "attached_to": w, "attachment_timestamp": 1, "phased_out": PhaseReturn::Indirect { attached_to: w }, "exile_permission": {"player": 0, "designation": "adventure", "action": "play"}, "exiled_face_down": {"lookers": [true, false, false, false]}});
    facts.extend(extra_f.as_object().unwrap().clone());
    // CR 400.7d, 608.2h: retain casting choices on a permanent and its last known values.
    let receipt = json!(history_query::CompletionCosts {
        oracle_id: oracle_id(&lg.prepared.catalog, "Darksteel Relic").to_owned(),
        face: mtg_contracts::CardFace::Front,
        selected: vec![ChosenOption {
            option: OptionRef::Printed(mtg_contracts::CastOptionKey::Printed(0)),
            times: 2,
            picked: None,
        }],
    });
    facts.insert("completion_costs".into(), receipt.clone());
    ls["state"]["objects"]["0"]["completion_costs"] = receipt;
    out.push(jstr(&ls));
    pass_round(&mut lg);
    lg.req();
    out.push(lg.snapshot().unwrap());

    // Retarget shapes
    let sh_d = r#"[{"place":{"at":"stack","holds":{"spells":true,"chosen":1}}}]"#;
    let sh_i = r#"[{"op":"kernel","source_block":0,"node":{"do":{"verb":"retarget_stack_object","what":{"ref":"target","slot":0},"mode":"change_all"}}}]"#;
    let oid = "c6f805c0-7d5a-4b31-a6e8-0a0000000001";
    let cat = clone_def("Lightning Bolt", "Single-target change", oid, |sh| {
        let p = sh.spell.as_mut().unwrap();
        (p.targets[0].things, p.instructions) = (j(sh_d), j(sh_i));
    });
    let h = "Lightning Bolt;Single-target change";
    let mut rg = g4(cat, h, "0:Mountain;0:Mountain", "Mountain");
    Driver::cast(&mut rg, CardId(0));
    pick_p(&mut rg, 0);
    Driver::pay(&mut rg, &[2]);
    let aff = rg.state.rules.stack[0].id;
    Driver::cast(&mut rg, CardId(1));
    pick_req(&mut rg, &Candidate::Stack { stack: aff });
    Driver::pay(&mut rg, &[3]);
    let sid = rg.state.rules.stack.last().unwrap().id;
    while req1(&mut rg).reason == Reason::Priority
        && rg.state.rules.stack.last().is_some_and(|e| e.id == sid)
    {
        Driver::pass(&mut rg);
    }
    out.push(rg.snapshot().unwrap());
    pick_p(&mut rg, 1);
    assert_eq!(req1(&mut rg).reason, Reason::Priority);
    assert_restorable(&rg);
    out.push(rg.snapshot().unwrap());

    // Library entry, found-card picks, moves and partition_captured shapes
    let mut ent = snap(entry_g);
    ent["state"]["frame"]["entry"]["force_tapped"] = true.into();
    let lib_out = |end, rnd| {
        let v = json!({"outcome": "effect", "actual": {"player": 0, "library": {"placed": {"end": end, "cards": [obj], "random": rnd}}}});
        json!(jval::<InstructionOutcome>(v))
    };
    let (mut comp, mut res) = (base.clone(), base["state"]["frames"][0].clone());
    (res["frame"]["cursor"], res["frame"]["outcomes"]) = (1.into(), json!([lib_out("top", false)]));
    chk_fr(&res);
    comp["state"]["frame"] = res;
    let mut bot = comp.clone();
    bot["state"]["frame"]["frame"]["outcomes"][0] = lib_out("bottom", true);
    bot["state"]["visibility"][0]["own_knowledge"] =
        json!([{"action": "library_bottom_randomized", "count": 2}]);
    out.extend([ent, comp, bot].iter().map(jstr));
    let stages = json!([
        {"stage": "choose", "chooser": 0, "remaining": [obj], "minimum": 0, "maximum": 2, "picked": [obj]},
        {"stage": "step", "progress": "moves", "objects": [obj], "controller": 0, "hosts": [[obj, obj]], "paid": [[obj, true]], "revealed": [[obj, obj], [obj, null]], "orders": [[0, [obj]]]},
        {"stage": "step", "progress": "partition_captured", "captured": {"chooser": 0, "pool": [obj], "phase": {"phase": "pick"}}},
        {"stage": "step", "progress": "partition_captured", "captured": {"chooser": 0, "pool": [obj], "phase": {"phase": "order_top", "selected": []}}},
        {"stage": "step", "progress": "partition_captured", "captured": {"chooser": 0, "pool": [obj], "phase": {"phase": "order_bottom", "selected": [obj], "top": []}}}
    ]);
    for st in stages.as_array().unwrap() {
        let mut s = base.clone();
        s["state"]["frame"]["task"]["stage"] = st.clone();
        chk_fr(&s["state"]["frame"]);
        out.push(jstr(&s));
    }

    // Kernel choice shapes
    let kc = super::kernel_control_tests::suspended_control();
    let (kcs, kco) = (snap(&kc), kc.obj(0));
    let kcases = json!([
        [{"stage": "optional_draws", "remaining": [1], "choices": [[0, "1"]]}, {}],
        [{"stage": "choosing", "asked": [{"by": 0, "for": 0}], "remaining": [{"by": 0, "for": 0}]}, {}],
        [{"stage": "run"}, {"0": {"objects": [kco]}, "1": {"die": {"natural": 14, "value": 15}}}],
        [{"stage": "run"}, {"0": {"answers": {"answers": [
            {"by": 0, "for": 0, "picked": {"value": {"value": "creature_type", "kind": "Bear"}}},
            {"for": 1, "picked": {"value": {"value": "card_type", "kind": "artifact"}}},
            {"by": 2, "for": 2, "picked": {"value": {"value": "colors", "colors": ["U"]}}},
            {"by": 3, "for": 3, "picked": {"things": [kco]}},
            {"by": 3, "for": 3, "picked": {"players": [1]}},
            {"by": 3, "for": 3, "picked": "nothing"},
        ]}}}],
        [{"stage": "run"}, {"0": {"inspected": {"cards": [kco], "shown_to": "all"}}}],
        [{"stage": "run"}, {"0": {"inspected": {"cards": [kco], "shown_to": {"only": 0}}}}],
        [{"stage": "run"}, {"0": {"inspected": {"cards": [kco], "shown_to": "own", "searched": true}}}]
    ]);
    for pair in kcases.as_array().unwrap() {
        let mut s = kcs.clone();
        let t = &mut s["state"]["frame"]["task"];
        (t["stage"], t["bindings"]) = (pair[0].clone(), pair[1].clone());
        chk_fr(&s["state"]["frame"]);
        out.push(jstr(&s));
    }

    // Intervening condition evidence
    let obss = json!([[{"read": "value", "value": "5"}], [{"read": "absent"}], [{"read": "value", "value": "2"}, {"read": "value", "value": "3"}]]);
    for obs in obss.as_array().unwrap() {
        let mut s = base.clone();
        let ce: ConditionEvidence = jval(json!({"passed": true, "observed": obs}));
        s["state"]["frames"][0]["frame"]["condition_check"] = json!(ce);
        out.push(jstr(&s));
    }

    // Damage counter order
    let mut ds = snap(repl0);
    let ord = &mut ds["state"]["frame"]["order"];
    ord["request"]["choice"]["detail"]["counter"] = json!({"counter": "minus_one_minus_one"});
    ord["request"]["choice"]["detail"]["damage_source"] = json!(repl0.obj(2));
    let mut pnd = ord["request"].clone();
    pnd["choice"]["detail"]["damage_source"] = json!(repl0.obj(3));
    let key = pnd["choice"]["offered"][0].clone();
    let mut acc = ds.clone();
    let ans_v = json!([{"request": pnd, "chosen": {"answer": "order", "key": key}}]);
    acc["state"]["frame"]["order"]["answers"] = ans_v;
    for detail in [
        json!({"member":"gain_life","amount":"1","source":obj}),
        json!({"member":"draw"}),
    ] {
        let mut player_order = ds.clone();
        let request = &mut player_order["state"]["frame"]["order"]["request"];
        request["holder"] = json!({"entity":"player","player":0});
        request.as_object_mut().unwrap().remove("shown");
        request["choice"]["detail"] = detail;
        let _: Snapshot = jval(player_order.clone());
        out.push(canonical(&player_order).unwrap());
    }
    for v in [ds, acc] {
        let _: Snapshot = jval(v.clone());
        out.push(canonical(&v).unwrap());
    }

    // Settled actions + damage settlements + pending batch + evaluated procedure
    let next = ObjectId {
        incarnation: obj.incarnation + 1,
        ..obj
    };
    let life = json!({"life": {"player": 0, "previous": "40", "current": "42"}});
    let disc = json!({"movements": [{"previous": obj, "successor": next, "from": {"zone": "hand", "owner": 0}, "destination": {"zone": "graveyard", "owner": 0}}], "action": {"action": "discard", "player": 0, "cycled": true}});
    let mut sa = base.clone();
    let sa_pairs = json!([
        [{"proposal": "gain_life", "player": 0, "amount": "2"}, life],
        [{"proposal": "discard_card", "object": obj, "player": 0}, disc],
        [{"proposal": "untap", "object": obj}, {"object": obj, "tapped": false}],
        [{"proposal": "destroy_permanent", "object": obj}, {"object": obj, "replacement": 1, "prevented": true, "undestroyed": "regenerated"}],
        [{"proposal": "destroy_permanent", "object": obj}, {"object": obj, "prevented": true, "undestroyed": {"effect": {"source": obj}}}],
        [{"proposal": "draw_attempt", "player": 0, "inherited":[key]}, {}],
        [{"proposal": "counter_stack_object", "target": 0, "countering": 1}, {}],
        [{"proposal": "destroy_permanent", "object": obj}, {"movement": {"previous": obj, "successor": next, "from": {"zone": "battlefield"}, "destination": {"zone": "exile"}, "redirect": {"proposed_destination": {"zone": "graveyard", "owner": 0}, "destination": {"zone": "exile"}, "applied": [{"by": "effect", "effect": {"effect": "static_ability", "ability": StaticKey::printed(obj, 0)}}], "printed": {"key": {"card": obj.card}, "at": {"from": "printed", "index": 0}}}}}]
    ]);
    sa["trace"]["records"] = json!([batch_val(mid, sa_pairs)]);
    let outs: Vec<InstructionOutcome> =
        jval(json!([{"outcome": "life", "actual": life}, {"outcome": "effect", "actual": disc}]));
    sa["state"]["frames"][0]["frame"]["outcomes"] = json!(outs);
    out.push(jstr(&sa));

    // Damage settlements
    let before = mid.object_before(obj).unwrap();
    let pd_s = r#"{"input":{"decision_id":1,"player":1,"answer":{"answer":"pick","picks":[[0]]}},"decision":{"token":1,"player":1,"reason":{"reason":"replacement","affected":{"entity":"player","player":1}},"candidates":[{"candidate":"replacement","choice":{"kind":"damage","effect":{"effect":"resolved","id":1},"damage":0}}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"allowed":[0],"min":1,"max":1,"repeat":false}],"rules":[]}}}"#;
    let pend_dmg: PendingInput = j(pd_s);
    let orig_rec = json!({"recipient": "player", "player": 1});
    let eff1 = json!({"effect": "resolved", "id": 1});
    let st = json!(EffectKey::StaticAbility {
        ability: StaticKey::printed(obj, 0)
    });
    let app0 = json!({"damage": 0, "recipient": orig_rec, "effect": eff1, "before": "4", "after": "3", "prevented": "1"});
    let perm_rec = json!({"recipient": "permanent", "object": obj});
    let app1 = json!({"damage": 0, "recipient": orig_rec, "effect": st, "before": "3", "after": "3", "prevented": "0", "recipient_after": perm_rec});
    let dmg_cases = json!([
        [orig_rec, [app0], [eff1], "40", "37", [{"commander": obj.card, "recipient": 1, "amount": "3", "previous": "0", "current": "3"}], []],
        [perm_rec, [app0, app1], [eff1, st], "0", "3", [], [{"hits": [0], "placer": 0}]]
    ]);
    for r in dmg_cases.as_array().unwrap() {
        let prop = json!({"proposal": "damage", "group": {"id": 1, "kind": "combat", "entries": [{"id": 0, "source": before, "source_handles": [], "controller": 0, "original_recipient": orig_rec, "recipient": r[0], "original_amount": "4", "amount": "3", "applied": r[2]}], "applications": r[1]}});
        let act = json!({"damage": {"transaction": 1, "hits": [{"id": 0, "source": before, "controller": 0, "recipient": r[0], "amount": "3"}], "results": [{"recipient": r[0], "previous": r[3], "current": r[4]}], "commander_damage": r[5], "cancelled": [1], "life_gains": [], "placements": r[6]}});
        let mut s = base.clone();
        s["state"]["pending"] = json!(pend_dmg);
        s["trace"]["records"] = json!([batch_val(mid, json!([[prop, act]]))]);
        out.push(jstr(&s));
    }

    let mut pb = base.clone();
    pb["state"]["frame"] = json!({"stage": "settle_batch", "batch": {"completion": {"completion": "instruction", "frame": base["state"]["frames"][0]["frame"]}, "cause": BatchCause::StateBased, "occurrences": [{"proposal": "destroy_permanent", "object": obj}]}});
    chk_fr(&pb["state"]["frame"]);
    out.push(jstr(&pb));

    let mut ep = base.clone();
    let mut task = json!(&mid.state.rules.frame);
    task["task"]["stage"] = json!({"stage": "await_procedure"});
    chk_fr(&task);
    let frames = ep["state"]["frames"].as_array_mut().unwrap();
    let link = frames.len();
    frames.push(task);
    let mut res = ep["state"]["frames"][0]["frame"].clone();
    res["procedure"] = json!(link);
    ep["state"]["frame"] = json!({"stage": "resolution_choice", "frame": res, "choice": {"choice": "copy_targets", "progress": {"copier": 0, "selected": []}}});
    chk_fr(&ep["state"]["frame"]);
    out.push(jstr(&ep));

    // Trigger event binding + what it triggered on
    let mut tg = mk_new(M.get().clone(), "0:Blood Artist;1:Grizzly Bears");
    let proposed = ProposedEvent::Move {
        object: tg.obj(1),
        destination: Zone::Graveyard { owner: PlayerId(1) },
    };
    tg.commit_batch(BatchCause::Fixture, EventGroup::Occurrence { proposed })
        .unwrap();
    let mut ts = snap(&tg);
    let row = &mut ts["state"]["pending_triggers"][0];
    row["binding"]["objects"]["subject"]["handles"] = row["source_handles"].clone();
    row["match_condition"] = json!({"passed": true, "observed": [{"read": "value", "value": "1"}]});
    out.push(jstr(&ts));
    let ch: MoveOutcome =
        jval(ts["state"]["pending_triggers"][0]["deed"]["moved"]["change"].clone());
    let bg = mk_new(M.get().clone(), "0:Grizzly Bears");
    let atk = bg.object_before(bg.obj(0)).unwrap();
    let m =
        json!({"attacker": atk, "defender": {"kind": "player", "player": 1, "most_life": true}});
    let nx = ObjectId {
        incarnation: ch.successor.incarnation + 1,
        ..ch.successor
    };
    let deeds = json!([
        {"act": "declares_attack", "who": 0, "proof": {"declaration": {"attackers": [m]}}},
        {"act": "attacks", "who": 0, "what": {"seen": atk}, "whom": 1, "proof": {"attack": {"defender": {"kind": "planeswalker", "object": ch.previous, "controller": 1}, "outpowered": true}}},
        {"moved": {"change": {"previous": ch.successor, "successor": nx, "from": ch.destination, "destination": {"zone": "exile"}, "redirect": null}}, "proof": {"resolved": {"paid": false}}},
        {"act": "declares_attack", "who": 0, "whom": 1, "proof": {"declaration": {"attackers": [m], "per_defender": true}}}
    ]);
    for w in deeds.as_array().unwrap() {
        let mut ts = ts.clone();
        if w["proof"]["declaration"]["per_defender"] == true {
            ts["state"]["pending_triggers"][0]["enchanted_player"] = json!(1);
        }
        let deed: Deed = jval(w.clone());
        ts["state"]["pending_triggers"][0]["deed"] = json!(deed);
        out.push(jstr(&ts));
    }

    // Extra snapshot fields + token identities + spell capture + opening actions + random choice + linked return + phase out
    let mut ex = base.clone();
    let rec_s = r#"{"sequence":1,"boundary":1,"decisions_seen":1,"concessions_seen":0,"record":{"kind":"event","event":{"event":"triggered_ability_not_placed","trigger_id":1,"stack_id":1,"reason":"no_modes_chosen"}}}"#;
    let hist_s = r#"[{"id":{"actual":{"occurrence":{"batch":0,"path":[]},"member":0}},"turn":1,"combat":null,"player":0,"fact":{"fact":"life","gain":true,"amount":"2"}},{"id":{"actual":{"occurrence":{"batch":1,"path":[]},"member":0}},"turn":1,"combat":null,"player":0,"fact":{"fact":"created_token"}}]"#;
    ex["trace"]["records"] = json!([j::<TraceRecord>(rec_s)]);
    ex["state"]["history"]["records"] = j(hist_s);
    let grant = json!({"static": {"source": {"object": obj}, "of": {"key": {"card": obj.card}, "at": {"from": "printed", "index": 0}}}});
    let used = json!({"source": {"object": obj}, "of": {"key": {"card": obj.card}, "at": {"from": "printed", "index": 0}}});
    ex["state"]["cast_uses"] = json!([[{"of": used, "count": 1}], [], [], []]);
    ex["state"]["stack"][0]["cast"]["permission"] = grant;
    ex["state"]["visibility"][0]["last_view"]["stack"][0]["permission_oracle_id"] =
        json!(B.get().definitions[0].oracle_id);
    ex["state"]["stack"][0]["cast"]["permission"]["static"]["selection"] =
        json!({"chosen": "creature_type", "kind": "Bear"});
    ex["state"]["players"][0]["marks"] = json!([{"name": "citys_blessing"}, {"name": "monarch"}]);
    ex["state"]["stack"][0]["copy_of"] = json!(0);
    let ce = |p, v: &str| json!({"passed": p, "observed": [{"read": "value", "value": v}]});
    ex["state"]["frames"][0]["frame"]["condition_check"] = ce(true, "2");
    ex["state"]["stack"][0]["mode_condition"] = ce(true, "1");
    ex["state"]["stack"][0]["cast"]["option_condition"] = ce(false, "0");
    out.push(jstr(&ex));

    let orig = copy0.state.rules.stack[0].source.unwrap();
    let def = B.get().definitions[0].clone();
    let p = &def.oracle_id;
    let o42 =
        json!({"stack_id": 42, "key": {"face": {"card": orig.card}}, "instruction": 0, "path": []});
    let tok_rows = json!([
        ["100000", null, {"original": orig, "stack_id": 42, "original_face_down": true}],
        ["100001", o42, mtg_contracts::PredefinedToken::Treasure.recipe()],
        ["100002", null, {"original": orig, "original_face_down": FaceDown::Listed(0)}],
        ["100003", null, {"original": orig, "copied_oracle_id": p}],
        ["100004", null, {"original": orig, "stack_id": 43, "original_face_down": false, "copied_oracle_id": p}]
    ]);
    let mut tv = snap(copy0);
    tv["state"]["tokens"] = json!({});
    for r in tok_rows.as_array().unwrap() {
        let v = json!({"source": orig, "origin": r[1], "spec": r[2], "definition": def});
        let t: mtg_core::testkit::tokens::TokenIdentity = jval(v);
        tv["state"]["tokens"][r[0].as_str().unwrap()] = json!(t);
    }
    out.push(canonical(&tv).unwrap());

    let mut sc = snap(mov_cap);
    let rt = sc["state"]["resolution_triggers"].as_object_mut().unwrap();
    rt.values_mut().next().unwrap()[0]["creator_program"] =
        json!({"kind": "spell", "mode": null, "alternate": true});
    out.push(canonical(&sc).unwrap());

    let mut oa = snap(rep0);
    oa["state"]["match_state"]["setup"]["phase"] =
        json!({"phase": "opening_actions", "players": [2, 3, 0, 1]});
    out.push(jstr(&oa));
    let mut ob = base.clone();
    let op_pairs = json!([
        [{"proposal": "setup", "action": {"action": "opening_action", "player": 2, "object": obj}}, {"setup": {"actual": "moved", "player": 2, "moves": [], "bottom": []}}],
        [{"proposal": "setup", "action": {"action": "opening_action", "player": 2, "object": null}}, {"setup": {"actual": "opening_actions_done", "player": 2}}]
    ]);
    ob["trace"]["records"] = json!([batch_val(mid, op_pairs)]);
    out.push(jstr(&ob));

    let objs = [0, 1, 2].map(|c| mid.obj(c));
    let rpools = [
        (json!({"objects": objs}), json!([objs[0]])),
        (json!({"die": {"sides": 20}}), json!([])),
    ];
    for (pool, sel) in rpools {
        let mut s = base.clone();
        s["state"]["frame"]["task"]["stage"] = json!({"stage": "step", "progress": "random_choice", "player": 0, "pool": pool, "sampling": {"stream": 5, "selected": sel}});
        chk_fr(&s["state"]["frame"]);
        out.push(jstr(&s));
    }
    let mut lr = base;
    let group =
        |link: u32| json!({"source": obj, "link": link, "origin": "Printed", "lenders": []});
    let link = json!({"row": "exile", "group": group(0), "card": mid.obj(1), "movement": {"batch": 1, "path": []}, "until_leaves": true});
    lr["state"]["linked_exile"] = json!([
        link, {"row": "player", "group": group(1), "player": 1},
        {"row": "pair", "a": obj, "b": mid.obj(2), "controller": 0},
        {"row": "on", "kind": "encoded", "card": mid.obj(1), "host": obj}
    ]);
    out.push(jstr(&lr));
    lr["state"].as_object_mut().unwrap().remove("linked_exile");
    lr["state"]["linked_returns"] = json!([[link]]);
    let lrf = json!({"stage": "linked_return", "group": {"resume": 0, "links": [link], "hosts": [[mid.obj(1), {"player": 1}]], "paid": [], "revealed": []}});
    lr["state"]["frame"] = json!(jval::<Frame>(lrf));
    out.push(jstr(&lr));

    let b = Board::witness("fmt").battlefield(0, "Grizzly Bears");
    let mut pg = Game::with_trace(b.libraries("Forest", 3).prepare(), TraceMode::Detailed);
    let bears = pg.obj(0);
    pg.phase_out_permanents(&[bears]).unwrap();
    let raw = pg.snapshot().unwrap();
    let mut ps: Value = j(&raw);
    ps["state"]["objects"]["0"]["phased_out"] = json!(PhaseReturn::Stranded);
    out.extend([raw, jstr(&ps)]);
    out
}

fn batch_val(g: &Game, pairs: Value) -> Value {
    let before = json!(g.trace().batches().next().unwrap().before);
    let rows = pairs.as_array().unwrap();
    let ch: Vec<_> = rows
        .iter()
        .map(|r| json!({"group": "occurrence", "proposed": r[0]}))
        .collect();
    let oc: Vec<_> = rows.iter().enumerate().map(|(i, r)| {
        json!({"id": {"batch": 0, "path": [i]}, "before": before, "proposed": r[0], "actual": r[1], "counter_changes": [], "quantities": []})
    }).collect();
    let rec: TraceRecord = jval(json!({
        "sequence": 0, "boundary": 1, "decisions_seen": 1, "concessions_seen": 0,
        "record": {"kind": "batch", "batch": {"batch_id": 0, "cause": {"cause": "fixture"}, "rules": [], "group": {"group": "ordered", "children": ch}, "before": before, "occurrences": oc}}
    }));
    json!(rec)
}

#[test]
fn saved_work_shape_fingerprint_is_pinned_to_work_version() {
    let mut samples = vec![];
    for g in representatives() {
        for v in (0..4).map(PlayerId) {
            let qs = [
                g.observe(v, Budget::new(1)),
                g.player_decision_for(v, Budget::new(1)),
            ];
            for r in qs {
                if let QueryResult::Incomplete { work, .. } = r {
                    samples.push(g.save_work(&work).unwrap());
                }
            }
        }
    }
    let g = stack_target_and_shields();
    let units = (6 + g.state.rules.objects.len() + g.state.rules.stack.len()) as u64;
    samples.push(obs_work(&g, PlayerId(0), units));

    let blk_sa = r#"{"functioning_zone":"battlefield","effect":{"rule":{"rule":{"rule":"combat","affects":{"subject":"live","scope":{"scope":"source"}},"rules":[{"combat":"declare","act":"be_blocked","other":{"kind":"any"},"says":{"says":"count","most":1}}]}}}}"#;
    let bf = "0:Grizzly Bears;1:Grizzly Bears;1:Grizzly Bears";
    let cat = add_sa(W, "Grizzly Bears", blk_sa);
    let mut bg = Game::new(step_p(cat, TurnStep::BeginningCombat, bf, None));
    let atks = pass_to(&mut bg, Reason::Attackers);
    let a = atks.attack(vec![(bg.obj(0), PlayerId(1))]);
    bg.reply(&atks, a);
    let blks = pass_to(&mut bg, Reason::Blockers);
    let bw: Value = j(&obs_work(&bg, blks.player, 1));
    let dec = bw["data"]["task"]["builder"]["decision"].clone();
    assert_eq!(dec["shape"]["ends"][0]["most"], 1);
    let mut root = g0(W.get().clone(), "", "0:Grizzly Bears");
    let prio = root.req();
    let u = root.observation_work_units(prio.player).unwrap() + 1;
    let q = root.search_context(prio.player, "formats".into(), Budget::new(u));
    let QueryResult::Incomplete { work, .. } = q else {
        panic!("susp")
    };
    let srch = root.save_work(&work).unwrap();
    root.restore_work(&srch).unwrap();
    let mut saved: Value = j(&srch);
    saved["data"]["task"]["observation"]["decision"] = dec.clone();
    saved["data"]["task"]["builder"]["decision"] = dec;
    samples.push(jstr(&saved));

    let ct = r#"{"slot":0,"selection_id":"line:0:0","chooser":"controller","stage":"announcement","things":[{"place":{"at":"battlefield"},"is":[{"atom":"type","kind":"creature"},{"atom":"counters","counter":null,"cmp":"exactly","value":"0"}]}]}"#;
    let cat = edit_sp(B, "Unsummon", |p| p.targets[0] = j(ct));
    let mut cg = g0(cat, "Unsummon", "0:Grizzly Bears;0:Island");
    Driver::cast(&mut cg, CardId(0));
    let p = cg.req().player;
    let raw = obs_work(&cg, p, 1);
    assert!(raw.contains(r#""reason":"targets""#) && !raw.contains(r#""atom":"counters""#));
    samples.push(raw);

    for (g, expected) in [
        (
            chosen_counter_removal_offer(),
            r#""reason":"counter_removal_cost""#,
        ),
        (
            chosen_mana_counter_removal_offer(),
            r#""reason":"counter_removal_cost""#,
        ),
        (saga_chapter(), r#""kind":"lore""#),
    ] {
        let u = g.observation_work_units(PlayerId(0)).unwrap() - 1;
        let raw = obs_work(&g, PlayerId(0), u);
        assert!(raw.contains(expected));
        samples.push(raw);
    }
    for raw in &samples {
        assert_eq!(j::<Value>(raw)["work_version"], WORK_VERSION);
    }
    check("work", WORK_VERSION, &samples);
}
