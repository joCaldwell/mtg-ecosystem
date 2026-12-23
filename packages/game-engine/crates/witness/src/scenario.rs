//! Compact declarative scenario runner for card witnesses.
//!
//! Board specs (`;` separated):
//!   `<owner>[><ctrl>]<B|H|G|E|C|L>[!] <Card Name>[*<N>]`
//!   `step=<Step>`, `life <seat>=<N>`, `seed=<byte>`, `libs <Name>*<N>`,
//!   `empty`, `any`, `unstarted`, `trace=<Off|Compact|Stream|Detailed>`, `profile=<name>`
//!
//! Script commands (`;` separated):
//!   One-shot: `play <c> [x=N] [t=...] [pay=...] [prio|check]`, `use <c>[.<idx>] [...]`
//!   Actions:  `cast <c>`, `cast_back <c>`, `cast_down <c>`, `cast_grant <c>[.back][@<src>]`,
//!             `face_up <c>`, `exile_hand <c>`, `unlock_left|unlock_right <c>`, `land <c>`, `land_back <c>`, `act <c>[.<idx>]`, `act_grant <c>`, `mana <c>`
//!   Answers:  `x <N>`, `num <N>`, `t <p0|c|s0|->,...`, `pay [c1,c2,...]`, `reserve <c,..|->`, `finish`,
//!             `finish_undo`, `opt <y|n>`, `flag <accept|decline|keep|mulligan|cmd|dest>`,
//!             `hyb <W|U|B|R|G|life|2>,...`, `col <W|U|B|R|G>`, `cols <W,U,...>` (split: one unit each),
//!             `div <t>,...|=` (one unit per listed target; `=` takes the offered defaults),
//!             `pick <i1,i2|->`, `pickc <c1,c2|->`, `pickp <s1,...>`, `ctype <Type>`, `mode <i1,...>`,
//!             `order <i1,...>`, `orderc <c1,...>`, `inst <i>`, `add_cost <i|->`
//!   Stepping: `pass [N]`, `choice`, `to <Step>`, `to_main <s>`, `to_turn <s>`, `to_choice`, `to_pending`, `to_player_kw <s>`,
//!             `atk <c>-><seat>,...|-`, `blk <b>-><a|->,...|-`, `refuse <pairs>`, `dmg_dist <c>=<N>,...`,
//!             `settle`, `settle_stack`, `settle_order`, `next_turn`, `concede <s>`, `restore`, `recover`,
//!             `leaves` (try each player leaving now: play goes on and can be saved), `chk <expectation>`
//!
//! Expectations (`;` separated; `<c>` may be a card id or `T0`/`T-1` for tokens):
//!   `life <s>=<N>`, `poison|energy|experience|rad <s>=<N>`, `zone <c>=<B|H0..H3|G0..G3|L0..L3|C0..C3|E|S|gone>`, `pt <c>=<P>/<T>`, `level <c>=<N|->`, `prepared <c>=<y|n>`, `statics <c>=<index,...|->`,
//!   `ctr <c>:<kind>=<N>`, `tap <c>=<y|n>`, `dmg <c>=<N>`, `ctrl <c>=<s>`, `inc <c>=<N>`,
//!   `attach <c>=<t|p0|->`, `phased <c>=<y|n>`, `hand <s>=<N>`, `gy <s>=<N>`, `lib <s>=<N>`, `exile=<N>`,
//!   `stack=<N>`, `triggers=<N>`, `reads <s>=<role:c,…|->`, `tok <s>[:<Name>]=<N>`, `kw <c>=<k1,k2|->`, `player_kw <s>=<k1,k2|->`, `has_kw <c>=<k>`, `no_kw <c>=<k>`,
//!   `qualities <c>=<name,...|->[/<lost>]`, `blocks <blocker>=<attacker|!attacker>`, `kw_changes <c>=<gained>/<lost>` (comma lists, `-` for empty), or `kw_changes <c>=-` for no change,
//!   `col <c>=<W,U,...|->`, `mana <s>=<R:2,G:1|->`, `mana_abils <c>=<W,U|->`, `subtypes <c>=<s1,s2|->`,
//!   `has_type <c>=<Kind>`, `kind <c>=<Kind>`, `no_pt <c>=y`, `monarch=<s|->`,
//!   `can_cast[_grant] <c>=<y|n|text=mana[=term|term][@name|-]>`, `stack_cast <seat>=<flashback|->@name|-`,
//!   `can_cast_back <c>=<y|n>`, `can_cast_down <c>=<y|n>`, `offer_to=<zone>[+tapped][/<rest>]|-`,
//!   `can_face_up <c>=<y|n>`, `can_exile_hand <c>=<y|n>`, `can_land <c>=<y|n>`, `can_act <c>[.<i>]=<y|n>`, `can_act_grant <c>=<y|n>`, `can_mana <c>=<y|n>`,
//!   `live <s>=<y|n>`, `step=<Step>`, `turn=<N>`, `face_down <c>=<y|n>`, `transforms <c>=<N>`,
//!   `cost=<G>[+<C,C>]`, `paid=<G>[+<C,C>|-]`, `reason=[<s>:]<Reason>`, `reason <life|->=Pay`, `offer_objs=<c1,c2|->`,
//!   `offer_count=<N>`, `offer_modes=<N>`, `offer_cost=<id>[=<G>[+<C,C>]]`, `offer_slot <i>=<min>..<max>`,
//!   `choosing V=C,M,N[,k|s][,2y,3n][,p]`, `has_offer=<cand>`, `no_offer=<cand>`, `private <s>=<N>`, `shuffles <s>=<N>`
use crate::names;
use mtg_contracts::kir::{CounterKind, PlayerCounterKind};
use mtg_contracts::{CardFace, Color, HybridPayment, KeywordAbility, Quantity};
use mtg_core::testkit::*;
use serde_json::json;
use std::collections::BTreeMap;

/// Build and start a witness `Game` from frozen `cards` and a compact `board` spec.
#[track_caller]
pub fn setup(cards: &[&str], board: &str) -> Game {
    let mut any_tier = false;
    let mut unstarted = false;
    let mut empty = false;
    let mut has_libs = false;
    let mut trace = TraceMode::Detailed;
    let mut profile = "witness";
    let mut seed = [7u8; 32];
    let mut step = TurnStep::PrecombatMain;
    let mut lives: Vec<(u8, i64)> = Vec::new();
    let mut libs: Option<(&str, usize)> = None;
    let mut placements: Vec<(u8, u8, Zone, bool, &str, usize)> = Vec::new();
    let mut lib_seats = [false; 4];

    for raw in parts(board) {
        if raw == "any" {
            any_tier = true;
        } else if raw == "unstarted" {
            unstarted = true;
        } else if raw == "empty" {
            empty = true;
        } else if let Some(s) = raw.strip_prefix("step=") {
            step = parse_step(s);
        } else if let Some(s) = raw.strip_prefix("seed=") {
            seed = [parse_u8(s); 32];
        } else if let Some(s) = raw.strip_prefix("trace=") {
            trace = match s {
                "Off" | "off" => TraceMode::Off,
                "Compact" | "compact" => TraceMode::Compact,
                "Stream" | "stream" => TraceMode::Stream,
                "Detailed" | "detailed" => TraceMode::Detailed,
                _ => panic!("unknown trace mode {s:?}"),
            };
        } else if let Some(s) = raw.strip_prefix("profile=") {
            profile = s;
        } else if let Some(rest) = raw.strip_prefix("life ") {
            let (s, v) = split_eq(rest);
            lives.push((parse_u8(s), parse_i64(v)));
        } else if let Some(rest) = raw.strip_prefix("libs ") {
            let (name, count) = split_count(rest);
            libs = Some((name, count));
            has_libs = true;
        } else {
            let (head, rest) = raw
                .split_once(' ')
                .unwrap_or_else(|| panic!("bad board item {raw:?}"));
            let (owner, ctrl, zone, is_cmd) = parse_placement_head(head);
            let (name, count) = split_count(rest.trim());
            if matches!(zone, Zone::Library { .. }) {
                lib_seats[usize::from(owner)] = true;
            }
            placements.push((owner, ctrl, zone, is_cmd, name, count));
        }
    }

    let mut b = if cards.is_empty() {
        Board::witness(profile)
    } else {
        Board::from_catalog(crate::prepared_catalog(cards, !any_tier), profile)
    }
    .step(step)
    .seed(seed);
    for (seat, amount) in lives {
        b.config.initial.life[usize::from(seat)] = Quantity::from(amount);
    }
    let mut next_id = 0u32;
    for (owner, ctrl, zone, is_cmd, name, count) in placements {
        for _ in 0..count {
            b = b.card(name, owner, ctrl, zone);
            if is_cmd {
                b = b.commander(CardId(next_id));
            }
            next_id += 1;
        }
    }
    if let Some((name, count)) = libs {
        b = b.libraries(name, count);
    } else if empty {
        b = b.empty_libraries();
    } else if lib_seats.iter().any(|&s| s) {
        for (seat, &has) in lib_seats.iter().enumerate() {
            if !has {
                for _ in 0..4 {
                    b = b.library_card("Island", seat as u8);
                }
            }
        }
    } else if !has_libs {
        b = b.libraries("Island", 4);
    }

    let mut g = b.game(trace);
    if !unstarted {
        g.req();
    }
    g
}

/// Execute a `;`-separated command script against `g`.
#[track_caller]
pub fn exec(g: &mut Game, script: &str) {
    for raw in parts(script) {
        run_cmd(g, raw);
    }
}

/// Verify a `;`-separated list of expected state assertions against `g`.
#[track_caller]
pub fn check(g: &Game, expected: &str) {
    for raw in parts(expected) {
        check_one(g, raw);
    }
}

/// The answer declaring `attacker->seat` or `blocker->attacker` pairs (`-` for none).
fn declaration(g: &Game, d: &Decision<Rules>, pairs: &str) -> Answer {
    let pairs = items(pairs).filter_map(|pair| pair.split_once("->"));
    let pairs = pairs.map(|(card, to)| (resolve_obj(g, card), to));
    match d.reason {
        Reason::Attackers => d.attack(pairs.map(|(a, s)| (a, PlayerId(parse_u8(s)))).collect()),
        _ => d.block(pairs.map(|(b, a)| (b, resolve_obj(g, a))).collect()),
    }
}

/// Run a full witness scenario: `setup`, `exec`, `check`, and `checked_recoverable`.
#[track_caller]
pub fn run(cards: &[&str], board: &str, script: &str, expected: &str) -> Game {
    let mut g = setup(cards, board);
    exec(&mut g, script);
    check(&g, expected);
    g.checked_recoverable();
    g
}

/// Run a table of `(label, cards, board, script, expected)` scenarios via `run`.
#[track_caller]
pub fn run_cases(cases: &[(&str, &[&str], &str, &str, &str)]) {
    for &(label, cards, board, script, expected) in cases {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(cards, board, script, expected);
        }));
        if let Err(payload) = outcome {
            let msg = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic");
            panic!("scenario [{label}] failed: {msg}");
        }
    }
}

/// Assert that tampering with a snapshot's `state` and recomputing its digest fails restore with `expected`.
#[track_caller]
pub fn reject_forged(g: &Game, tamper: impl FnOnce(&mut serde_json::Value), expected: &str) {
    let mut forged: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    tamper(&mut forged["state"]);
    forged["state_sha256"] = digest(&forged["state"]).unwrap().into();
    let err = Game::restore(g.prepared.as_ref().clone(), &forged.to_string())
        .err()
        .expect("forged state unexpectedly restored");
    assert!(err.contains(expected), "expected {expected:?} in {err:?}");
}

fn parts(spec: &str) -> impl Iterator<Item = &str> {
    spec.split(';').map(str::trim).filter(|s| !s.is_empty())
}

fn items(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// Expected list with a dash for no values.
fn values(s: &str) -> impl Iterator<Item = &str> {
    items(if s == "-" { "" } else { s })
}

fn split_eq(s: &str) -> (&str, &str) {
    s.split_once('=')
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or_else(|| panic!("expected key=value, got {s:?}"))
}

fn split_count(s: &str) -> (&str, usize) {
    if let Some((name, n)) = s.rsplit_once('*')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return (name.trim(), n.parse().unwrap());
    }
    (s.trim(), 1)
}

fn parse_u8(s: &str) -> u8 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid u8 {s:?}"))
}

fn parse_u32(s: &str) -> u32 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid u32 {s:?}"))
}

fn parse_i64(s: &str) -> i64 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid i64 {s:?}"))
}

fn parse_bool(s: &str) -> bool {
    match s.trim() {
        "y" | "yes" | "true" | "1" => true,
        "n" | "no" | "false" | "0" => false,
        _ => panic!("invalid bool {s:?}"),
    }
}

fn parse_color(s: &str) -> Color {
    match s.trim() {
        "W" | "w" | "white" => Color::W,
        "U" | "u" | "blue" => Color::U,
        "B" | "b" | "black" => Color::B,
        "R" | "r" | "red" => Color::R,
        "G" | "g" | "green" => Color::G,
        "C" | "c" | "colorless" => Color::C,
        _ => panic!("invalid color {s:?}"),
    }
}

fn parse_step(s: &str) -> TurnStep {
    match s.trim() {
        "Untap" => TurnStep::Untap,
        "Upkeep" => TurnStep::Upkeep,
        "Draw" => TurnStep::Draw,
        "Main" | "PrecombatMain" => TurnStep::PrecombatMain,
        "BeginCombat" | "BeginningCombat" => TurnStep::BeginningCombat,
        "Attackers" | "DeclareAttackers" => TurnStep::DeclareAttackers,
        "Blockers" | "DeclareBlockers" => TurnStep::DeclareBlockers,
        "FirstStrikeDamage" => TurnStep::FirstStrikeDamage,
        "CombatDamage" => TurnStep::CombatDamage,
        "EndCombat" => TurnStep::EndCombat,
        "Main2" | "PostcombatMain" => TurnStep::PostcombatMain,
        "End" => TurnStep::End,
        "Cleanup" => TurnStep::Cleanup,
        _ => panic!("unknown TurnStep {s:?}"),
    }
}

fn parse_placement_head(head: &str) -> (u8, u8, Zone, bool) {
    let (head, is_cmd) = match head.strip_suffix('!') {
        Some(h) => (h, true),
        None => (head, false),
    };
    let zone_ch = head
        .chars()
        .last()
        .unwrap_or_else(|| panic!("empty placement head"));
    let seats = &head[..head.len() - zone_ch.len_utf8()];
    let (owner, ctrl) = match seats.split_once('>') {
        Some((o, c)) => (parse_u8(o), parse_u8(c)),
        None => {
            let s = parse_u8(seats);
            (s, s)
        }
    };
    let zone = match zone_ch {
        'B' => Zone::Battlefield,
        'H' => Zone::Hand {
            owner: PlayerId(owner),
        },
        'G' => Zone::Graveyard {
            owner: PlayerId(owner),
        },
        'E' => Zone::Exile,
        'C' => Zone::Command {
            owner: PlayerId(owner),
        },
        'L' => Zone::Library {
            owner: PlayerId(owner),
        },
        _ => panic!("unknown placement zone {zone_ch:?} in {head:?}"),
    };
    (owner, ctrl, zone, is_cmd)
}

fn parse_zone(s: &str) -> Zone {
    match s.trim() {
        "B" => Zone::Battlefield,
        "E" => Zone::Exile,
        "S" => Zone::Stack,
        other => {
            let mut chars = other.chars();
            let tag = chars.next().unwrap_or_else(|| panic!("empty zone"));
            let seat = PlayerId(parse_u8(chars.as_str()));
            match tag {
                'H' => Zone::Hand { owner: seat },
                'G' => Zone::Graveyard { owner: seat },
                'L' => Zone::Library { owner: seat },
                'C' => Zone::Command { owner: seat },
                _ => panic!("unknown zone {other:?}"),
            }
        }
    }
}

fn parse_keyword(s: &str) -> KeywordAbility {
    let normalized = s.trim().to_ascii_lowercase().replace('-', " ");
    serde_json::from_value(serde_json::Value::String(normalized.clone()))
        .unwrap_or_else(|_| panic!("unknown keyword {s:?} (normalized {normalized:?})"))
}

fn parse_counter(s: &str) -> CounterKind {
    match s.trim() {
        "+1" | "+1/+1" => CounterKind::PlusOnePlusOne,
        "-1" | "-1/-1" => CounterKind::MinusOneMinusOne,
        "loyalty" => CounterKind::Loyalty,
        "stun" => CounterKind::Stun,
        "lore" => CounterKind::Lore,
        "level" => CounterKind::Level,
        "time" => CounterKind::Time,
        "shield" => CounterKind::Shield,
        "finality" => CounterKind::Finality,
        other => {
            if let Some(kw) = other.strip_prefix("kw:") {
                CounterKind::Keyword {
                    keyword: parse_keyword(kw),
                }
            } else {
                CounterKind::Named {
                    name: other.to_owned(),
                }
            }
        }
    }
}

fn resolve_card(g: &Game, tok: &str) -> CardId {
    let s = tok.trim();
    if let Some(rest) = s.strip_prefix('T') {
        let keys: Vec<CardId> = g.state.rules.tokens.keys().copied().collect();
        if rest == "-1" {
            return *keys.last().expect("no tokens on board for T-1");
        }
        let idx = parse_u32(rest) as usize;
        return *keys
            .get(idx)
            .unwrap_or_else(|| panic!("token index {idx} out of range (have {})", keys.len()));
    }
    CardId(parse_u32(s))
}

fn resolve_obj(g: &Game, tok: &str) -> ObjectId {
    g.obj(resolve_card(g, tok).0)
}

fn parse_mana_cost(s: &str) -> ManaCost {
    let s = s.trim();
    let (gen_s, col_s) = match s.split_once('+') {
        Some((g, c)) => (g.trim(), Some(c.trim())),
        None => (s, None),
    };
    let generic = Quantity::from(parse_i64(gen_s));
    let colored = match col_s {
        Some(c) if !c.is_empty() && c != "-" => c
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(parse_color)
            .collect(),
        _ => Vec::new(),
    };
    ManaCost { generic, colored }
}

fn parse_targets(g: &Game, s: &str) -> Vec<TargetEntity> {
    if s.trim() == "-" {
        return Vec::new();
    }
    s.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|tok| {
            if let Some(p) = tok.strip_prefix('p') {
                TargetEntity::Player {
                    player: PlayerId(parse_u8(p)),
                }
            } else {
                TargetEntity::Object {
                    object: resolve_obj(g, tok),
                }
            }
        })
        .collect()
}

fn parse_target_candidates(g: &Game, s: &str) -> Vec<Candidate<Rules>> {
    if s.trim() == "-" {
        return Vec::new();
    }
    s.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|tok| {
            if let Some(p) = tok.strip_prefix('p') {
                Candidate::Player {
                    player: PlayerId(parse_u8(p)),
                }
            } else if let Some(si) = tok.strip_prefix('s') {
                Candidate::Stack {
                    stack: g.state.rules.stack[parse_u32(si) as usize].id,
                }
            } else {
                Candidate::Object {
                    object: resolve_obj(g, tok),
                }
            }
        })
        .collect()
}

fn parse_u32_list(s: &str) -> Vec<u32> {
    if s.trim() == "-" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for tok in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if let Some((a, b)) = tok.split_once("..=") {
            out.extend(parse_u32(a)..=parse_u32(b));
        } else if let Some((a, b)) = tok.split_once("..") {
            out.extend(parse_u32(a)..parse_u32(b));
        } else {
            out.push(parse_u32(tok));
        }
    }
    out
}

fn resolve_card_list(g: &Game, s: &str) -> Vec<u32> {
    if s.trim() == "-" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for tok in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if let Some((a, b)) = tok.split_once("..=") {
            out.extend(parse_u32(a)..=parse_u32(b));
        } else if let Some((a, b)) = tok.split_once("..") {
            out.extend(parse_u32(a)..parse_u32(b));
        } else {
            out.push(resolve_card(g, tok).0);
        }
    }
    out
}

/// A script can reach the end of the game before its requested stopping point.
#[track_caller]
fn next_decision(boundary: Advance) -> Option<Decision<Rules>> {
    match boundary {
        Advance::AwaitingDecision(d) => Some(d),
        Advance::Finished { .. } | Advance::Draw => None,
        other => panic!("unexpected advance {other:?}"),
    }
}

/// Answer only decisions the command allows, stopping at its goal or game end.
#[track_caller]
fn advance_until(
    g: &mut Game,
    quantum: u64,
    limit: usize,
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Option<Decision<Rules>> {
    for _ in 0..limit {
        let d = next_decision(Driver::settle(g, quantum))?;
        if stop(g, &d) {
            return Some(d);
        }
        g.reply(&d, default_answer(&d));
    }
    panic!("stop condition not reached within {limit} decisions")
}

#[track_caller]
fn advance_auto(
    g: &mut Game,
    stop: impl Fn(&Game, &Decision<Rules>) -> bool,
) -> Option<Decision<Rules>> {
    advance_until(g, u64::MAX, 256, stop)
}

/// Pass until the stack is idle, optionally accepting trigger order decisions.
#[track_caller]
fn settle_stack(g: &mut Game, quantum: u64, order: bool) {
    advance_until(g, quantum, 64, |g, d| match d.reason {
        Reason::Priority => {
            g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty()
        }
        Reason::OrderTriggers if order => {
            assert_restorable(g);
            false
        }
        _ => panic!("unexpected decision settling stack: {d:?}"),
    });
}

/// First granted activation offered on this permanent.
fn granted_action(g: &Game, card: &str) -> Option<Action<Rules>> {
    let id = resolve_obj(g, card);
    g.next_test_decision()
        .candidates
        .into_iter()
        .find_map(|candidate| match candidate {
            Candidate::Action {
                action:
                    a @ Action::ActivateAbility {
                        object,
                        ability: ActivatedAbilityIdentity::Granted { .. },
                    },
            } if object == id => Some(a),
            _ => None,
        })
}

#[track_caller]
fn run_driver_cmd(g: &mut Game, is_ability: bool, args: &str) {
    let mut tokens = args.split_whitespace();
    let head = tokens.next().expect("missing card id in play/use");
    let action = if is_ability {
        priority_action(g, "act", head)
    } else {
        priority_action(g, "cast", head)
    };
    let mut x = None;
    let mut targets = None;
    let mut lands: Option<Vec<u32>> = None;
    let mut mode = "resolve";
    for tok in tokens {
        if let Some(v) = tok.strip_prefix("x=") {
            x = Some(parse_i64(v));
        } else if let Some(v) = tok.strip_prefix("t=") {
            targets = Some(parse_targets(g, v));
        } else if let Some(v) = tok.strip_prefix("pay=") {
            lands = Some(resolve_card_list(g, v));
        } else if matches!(tok, "prio" | "resolve" | "check") {
            mode = tok;
        } else {
            panic!("unknown play/use arg {tok:?}");
        }
    }
    Driver::action(g, action);
    if let Some(v) = x {
        let d = g.expect_decision(g.next_test_decision().player.0, Reason::AnnounceX);
        g.reply(&d, Answer::Number { value: v.into() });
    }
    let mut driver = g.finish_pay();
    if let Some(t) = targets {
        driver = driver.targets(t);
    }
    let lands_ref = lands.as_deref();
    if let Some(l) = lands_ref {
        driver = driver.pay(l);
    }
    driver.to_priority();
    if mode != "prio" {
        settle_stack(g, u64::MAX, false);
        if mode == "check" {
            g.checked_recoverable();
        }
    }
}

#[track_caller]
fn next_checked(g: &mut Game) -> Decision<Rules> {
    let d = g.req();
    if d.reason != Reason::Priority {
        assert_restorable(g);
    }
    d
}

/// Use the same priority action for a command and its can_ assertion.
#[track_caller]
fn priority_action(g: &Game, cmd: &str, arg: &str) -> Action<Rules> {
    if cmd == "cast_grant" {
        let (card, source) = arg
            .split_once('@')
            .map_or((arg, None), |(c, s)| (c, Some(resolve_obj(g, s))));
        let (card, face) = match card.split_once('.') {
            Some((c, "back")) => (c, CardFace::Back),
            Some((c, "front")) => (c, CardFace::Front),
            _ => (card, CardFace::Front),
        };
        return Action::CastGranted {
            card: resolve_obj(g, card),
            face: face.into(),
            source,
        };
    }
    if cmd == "act" {
        let (card, index) = arg
            .split_once('.')
            .map_or((arg, 0), |(c, i)| (c, parse_u32(i)));
        return Action::ActivateAbility {
            object: resolve_obj(g, card),
            ability: ActivatedAbilityIdentity::Printed { index },
        };
    }
    let object = resolve_obj(g, arg);
    match cmd {
        "cast" => Action::Cast { card: object },
        "cast_back" => Action::CastBackFace { card: object },
        "cast_fused" => Action::CastFused { card: object },
        "cast_down" => Action::CastFaceDown { card: object },
        "exile_hand" => Action::ExileFromHand { card: object },
        "land" => Action::PlayLand { object },
        "land_back" => Action::PlayLandBackFace { object },
        "mana" => Action::ActivateMana { object },
        "face_up" | "face_up_cost" => Action::TurnFaceUp {
            object,
            route: [FaceUpRoute::Morph, FaceUpRoute::ManaCost][usize::from(cmd == "face_up_cost")],
        },
        // CR 709.5e: `unlock_left`/`unlock_right` open that door.
        "unlock_left" | "unlock_right" => Action::UnlockDoor {
            permanent: object,
            half: [DoorHalf::Left, DoorHalf::Right][usize::from(cmd == "unlock_right")],
        },
        _ => panic!("unknown priority action {cmd}"),
    }
}

#[track_caller]
fn run_cmd(g: &mut Game, raw: &str) {
    let (cmd, rest) = raw
        .split_once(' ')
        .map_or((raw, ""), |(c, r)| (c, r.trim()));
    match cmd {
        "play" => run_driver_cmd(g, false, rest),
        "use" => run_driver_cmd(g, true, rest),
        "act_grant" => Driver::action(g, granted_action(g, rest).expect("no granted activation")),
        "cast" | "cast_back" | "cast_fused" | "cast_down" | "exile_hand" | "land" | "land_back"
        | "cast_grant" | "face_up" | "face_up_cost" | "unlock_left" | "unlock_right" | "act" => {
            Driver::action(g, priority_action(g, cmd, rest));
        }
        // `mana N.O=P`: option O with output P chosen up front.
        "mana" => {
            let mut parts = rest.split(['.', '=']);
            let obj = resolve_obj(g, parts.next().unwrap());
            let d = g.req();
            let mut ans = match d.reason {
                Reason::Mana { .. } => d.activate_mana(obj),
                _ => d
                    .pick_one(&Candidate::Action {
                        action: Action::ActivateMana { object: obj },
                    })
                    .unwrap(),
            };
            if let Answer::Pay {
                pay: PayAnswer::Activate { option, output, .. },
            } = &mut ans
            {
                (*option, *output) = (parts.next().map(parse_u32), parts.next().map(parse_u32));
            }
            g.reply(&d, ans);
        }
        "x" | "num" => {
            let d = next_checked(g);
            g.reply(
                &d,
                Answer::Number {
                    value: Quantity::from(parse_i64(rest)),
                },
            );
        }
        "t" => {
            let d = next_checked(g);
            let picks = if rest.contains('|') {
                rest.split('|')
                    .map(|seg| {
                        parse_target_candidates(g, seg)
                            .iter()
                            .map(|c| d.index(c).unwrap())
                            .collect()
                    })
                    .collect()
            } else {
                let cands = parse_target_candidates(g, rest);
                match &d.shape {
                    Shape::Pick { slots, .. } if slots.len() > 1 && cands.len() == slots.len() => {
                        cands.iter().map(|c| vec![d.index(c).unwrap()]).collect()
                    }
                    _ => vec![cands.iter().map(|c| d.index(c).unwrap()).collect()],
                }
            };
            g.reply(&d, Answer::Pick { picks });
        }
        "pay" => {
            if rest.is_empty() {
                g.finish_pay().to_priority();
            } else {
                let lands = resolve_card_list(g, rest);
                Driver::pay(g, &lands);
            }
        }
        // Stages convoke/improvise taps (CR 702.51a); the engine assigns symbols, `-` clears.
        "reserve" => {
            let d = next_checked(g);
            let picks = resolve_card_list(g, rest)
                .into_iter()
                .map(|c| TapPick {
                    candidate: d.index(&Candidate::Object { object: g.obj(c) }).unwrap(),
                    pay: None,
                })
                .collect();
            let pay = PayAnswer::Tap { picks };
            g.reply(&d, Answer::Pay { pay });
        }
        "finish" | "finish_undo" | "cancel" => {
            let d = next_checked(g);
            let pay = PayAnswer::Finish {
                undo_on_failure: cmd == "finish_undo",
            };
            let ans = match cmd {
                "cancel" => Answer::Cancel,
                _ => Answer::Pay { pay },
            };
            g.reply(&d, ans);
            g.complete_test_mana();
        }
        "opt" => {
            let _ = next_checked(g);
            g.answer_optional(parse_bool(rest));
        }
        "flag" => {
            let d = next_checked(g);
            let flag = match rest {
                "accept" | "y" => Flag::Accept,
                "decline" | "n" => Flag::Decline,
                "keep" => Flag::Keep,
                "mulligan" => Flag::Mulligan,
                "cmd" => Flag::CommandZone,
                "dest" => Flag::Destination,
                _ => panic!("unknown flag {rest:?}"),
            };
            g.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
        }
        "hyb" => {
            let d = next_checked(g);
            let payments = items(rest).map(|tok| match tok {
                "life" | "P" => HybridPayment::PayTwoLife,
                "2" => HybridPayment::PayTwoGeneric,
                c => HybridPayment::Mana(parse_color(c)),
            });
            let picks = vec![vec![crate::outcome_at(&d, payments.collect())]];
            g.reply(&d, Answer::Pick { picks });
        }
        // `div T,T,..` divides among targets (CR 601.2d).
        "div" if rest == "=" => {
            let d = next_checked(g);
            let amounts = match &d.shape {
                Shape::Distribute {
                    default_amounts, ..
                } => default_amounts.clone(),
                _ => panic!("expected a distribution, got {d:?}"),
            };
            g.reply(&d, Answer::Distribute { amounts });
        }
        "col" | "cols" | "div" => {
            let d = next_checked(g);
            let picked = match cmd {
                "div" => parse_target_candidates(g, rest),
                _ => items(rest)
                    .map(parse_color)
                    .map(|color| Candidate::Color { color })
                    .collect(),
            };
            let indices: Vec<u32> = picked.iter().map(|c| d.index(c).unwrap()).collect();
            // A distribution takes one unit per listed color or target.
            let ans = match &d.shape {
                Shape::Distribute { buckets, .. } => Answer::Distribute {
                    amounts: buckets
                        .iter()
                        .map(|b| indices.iter().filter(|i| **i == b.candidate).count())
                        .map(|n| Quantity::from(n as i64))
                        .collect(),
                },
                _ => Answer::Pick {
                    picks: vec![indices],
                },
            };
            g.reply(&d, ans);
        }
        "pick" => {
            let d = next_checked(g);
            let ids = parse_u32_list(rest);
            let ans = match d.shape {
                Shape::Order { .. } => Answer::Order { order: ids },
                _ => Answer::Pick { picks: vec![ids] },
            };
            g.reply(&d, ans);
        }
        // A card names its object, or the replacement it is the source of.
        "pickc" | "orderc" => {
            let d = next_checked(g);
            let ids: Vec<u32> = resolve_card_list(g, rest)
                .into_iter()
                .map(|c| {
                    let object = g.obj(c);
                    d.index(&Candidate::Object { object })
                        .or_else(|| d.index(replacement_from(&d, object)?))
                        .unwrap()
                })
                .collect();
            let ans = match d.shape {
                Shape::Order { .. } => Answer::Order { order: ids },
                _ => Answer::Pick { picks: vec![ids] },
            };
            g.reply(&d, ans);
        }
        // CR 205.3m: answer a creature-type choice by name ("ctype Bear").
        "ctype" => {
            let d = next_checked(g);
            let kind = mtg_contracts::kir::CreatureType::from_name(rest.trim()).unwrap();
            let ans = d.pick_one(&Candidate::CreatureType { kind }).unwrap();
            g.reply(&d, ans);
        }
        "pickp" => {
            let d = next_checked(g);
            let ids: Vec<u32> = parse_u32_list(rest)
                .into_iter()
                .map(|s| {
                    d.index(&Candidate::Player {
                        player: PlayerId(s as u8),
                    })
                    .unwrap()
                })
                .collect();
            g.reply(&d, Answer::Pick { picks: vec![ids] });
        }
        "mode" => {
            let d = next_checked(g);
            let want: Vec<u8> = parse_u32_list(rest).into_iter().map(|v| v as u8).collect();
            let answer = d
                .mode_answers()
                .remove(&want)
                .unwrap_or_else(|| panic!("mode {want:?} not offered in {d:?}"));
            g.reply(&d, answer);
        }
        "order" => {
            let d = next_checked(g);
            g.reply(
                &d,
                Answer::Order {
                    order: parse_u32_list(rest),
                },
            );
        }
        "inst" => {
            let d = next_checked(g);
            let ans = d
                .pick_one(&Candidate::Instruction {
                    index: parse_u8(rest),
                })
                .unwrap();
            g.reply(&d, ans);
        }
        "add_cost" => {
            let d = next_checked(g);
            let Shape::Pick { slots, .. } = &d.shape else {
                panic!("expected cost pick")
            };
            let mut picks = vec![vec![]; slots.len()];
            for want in items(rest).filter(|&s| s != "-") {
                let index = want.parse().unwrap_or_else(|_| {
                    d.candidates
                        .iter()
                        .position(
                            |c| matches!(c, Candidate::CastOption { label, .. } if names(label, want)),
                        )
                        .unwrap_or_else(|| panic!("additional cost {want:?} not in {d:?}"))
                        as u32
                });
                let slot = slots
                    .iter()
                    .position(|s| s.allowed.contains(&index))
                    .unwrap();
                picks[slot].push(index);
            }
            g.reply(&d, Answer::Pick { picks });
        }
        "pass" => {
            for _ in 0..rest.parse().unwrap_or(1) {
                let Some(d) = next_decision(Driver::settle(g, u64::MAX)) else {
                    return;
                };
                g.reply(&d, d.pass());
            }
        }
        "req" => _ = g.req(),
        "choice" => _ = advance_until(g, 1, 64, |_, d| d.reason != Reason::Priority),
        // Stop mid-resolution, before state-based actions or trigger placement.
        "to_pending" | "to_player_kw" => {
            for _ in 0..128 {
                if match cmd {
                    "to_pending" => !g.state.rules.pending_triggers.is_empty(),
                    _ => !g.observe_seat(0).view.players[parse_u8(rest) as usize]
                        .keywords
                        .is_empty(),
                } {
                    return;
                }
                let Some(d) = (match g.advance(Budget::new(1)) {
                    Advance::Suspended { .. } => continue,
                    boundary => next_decision(boundary),
                }) else {
                    return;
                };
                assert_eq!(d.reason, Reason::Priority);
                g.reply(&d, d.pass());
            }
            panic!("did not reach {raw}");
        }
        "to_choice" => {
            advance_auto(g, |_, d| {
                !matches!(
                    d.reason,
                    Reason::Priority | Reason::Attackers | Reason::Blockers | Reason::OrderTriggers
                )
            });
        }
        "to" => {
            let step = parse_step(rest);
            advance_auto(g, |game, d| match step {
                TurnStep::DeclareAttackers => d.reason == Reason::Attackers,
                TurnStep::DeclareBlockers => d.reason == Reason::Blockers,
                _ => game.state.rules.turn.step == step && d.reason == Reason::Priority,
            });
        }
        "to_main" => {
            let seat = PlayerId(parse_u8(rest));
            let start_turn = g.state.rules.turn.number;
            let same_start = g.state.rules.turn_owner == seat
                && g.state.rules.turn.step == TurnStep::PrecombatMain;
            advance_auto(g, |game, d| {
                game.state.rules.turn_owner == seat
                    && game.state.rules.turn.step == TurnStep::PrecombatMain
                    && d.reason == Reason::Priority
                    && d.player == seat
                    && (!same_start || game.state.rules.turn.number > start_turn)
            });
        }
        "to_turn" => {
            let seat = PlayerId(parse_u8(rest));
            let start_turn = g.state.rules.turn.number;
            advance_auto(g, |game, d| {
                game.state.rules.turn.number > start_turn
                    && game.state.rules.active == Some(seat)
                    && d.reason == Reason::Priority
                    && game.state.rules.stack.is_empty()
            });
        }
        "atk" | "blk" | "refuse" => {
            let Some(d) = advance_auto(g, |_, d| {
                d.reason == Reason::Attackers && cmd != "blk"
                    || d.reason == Reason::Blockers && cmd != "atk"
            }) else {
                return;
            };
            assert_restorable(g);
            let answer = declaration(g, &d, rest);
            match cmd {
                "refuse" => assert!(g.respond(d.player, d.id, answer).is_err(), "legal: {rest}"),
                _ => g.reply(&d, answer),
            }
        }
        "dmg_dist" => {
            let d = next_checked(g);
            let dist: Vec<(ObjectId, Quantity)> = items(rest)
                .map(|pair| {
                    let (c, n) = split_eq(pair);
                    (resolve_obj(g, c), Quantity::from(parse_i64(n)))
                })
                .collect();
            g.reply(&d, d.damage_to(dist));
        }
        "chk" => check_one(g, rest),
        "settle" | "settle_stack" | "settle_order" => {
            let order = cmd == "settle_order";
            settle_stack(g, if order { u64::MAX } else { 1 }, order);
            if cmd == "settle_stack" {
                assert_restorable(g);
            } else {
                g.checked_recoverable();
            }
        }
        "next_turn" => {
            let turn = g.state.rules.turn.number;
            advance_until(g, u64::MAX, 100, |g, d| {
                if g.state.rules.turn.number > turn {
                    return true;
                }
                assert!(
                    matches!(d.reason, Reason::Priority | Reason::Attackers),
                    "unexpected turn boundary {d:?}"
                );
                false
            });
        }
        "concede" => {
            g.concede(PlayerId(parse_u8(rest))).unwrap();
        }
        "leaves" => {
            for player in g.live_players() {
                let mut left = g.fork();
                left.concede(player).unwrap();
                if let Advance::Fault(reason) = left.advance(Budget::unlimited()) {
                    panic!("{player:?} leaves: {reason}");
                }
                assert_restorable(&left);
            }
        }
        "restore" => assert_restorable(g),
        "recover" => g.checked_recoverable(),
        _ => panic!("unknown script command {raw:?}"),
    }
}

#[track_caller]
fn check_one(g: &Game, raw: &str) {
    let (lhs, rhs) = split_eq(raw);
    let (key, arg) = lhs.split_once(' ').unwrap_or((lhs, ""));
    let arg = arg.trim();
    let context = || g.observe_seat(parse_u8(arg)).decision_context.unwrap();
    let obj = || g.current(resolve_obj(g, arg)).unwrap();
    let top = || g.state.rules.stack.last().expect("empty stack");
    let permission = |name: &str| (name != "-").then(|| oracle_id(&g.prepared.catalog, name));
    let keywords = |s: &str| values(s).map(parse_keyword).collect::<Vec<_>>();
    let kw_wire = |s| values(s).map(|k| keyword_wire(parse_keyword(k)));
    let colors = || values(rhs).map(parse_color).collect::<Vec<_>>();
    match key {
        "life" | "poison" | "energy" | "experience" | "rad" => {
            let player = &g.state.rules.players[usize::from(parse_u8(arg))];
            let zero = Quantity::zero();
            let balance = match PlayerCounterKind::named(key) {
                Some(kind) => player.counters.get(&kind).unwrap_or(&zero),
                None => &player.life,
            };
            assert_eq!(*balance, Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "zone" => {
            let card = resolve_card(g, arg);
            if rhs == "gone" {
                assert!(g.object_id(card).is_none(), "{raw}");
            } else {
                assert_eq!(g.card_zone(card.0), Some(parse_zone(rhs)), "{raw}");
            }
        }
        "inc" => assert_eq!(resolve_obj(g, arg).incarnation, parse_u32(rhs), "{raw}"),
        "pt" => {
            let (p, t) = rhs.split_once('/').expect("pt P/T");
            let want = (Quantity::from(parse_i64(p)), Quantity::from(parse_i64(t)));
            assert_eq!(g.pt(resolve_obj(g, arg)), want, "{raw}");
        }
        "ctr" => {
            let (c, kind) = arg.split_once(':').expect("ctr C:KIND");
            let got = g
                .current(resolve_obj(g, c))
                .unwrap()
                .counter_count(&parse_counter(kind));
            assert_eq!(got, Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "tap" => assert_eq!(obj().tapped, parse_bool(rhs), "{raw}"),
        "dmg" => assert_eq!(obj().marked_damage, Quantity::from(parse_i64(rhs)), "{raw}"),
        "ctrl" => assert_eq!(obj().controller, PlayerId(parse_u8(rhs)), "{raw}"),
        "attach" => {
            let obj = obj();
            let want = if rhs == "-" {
                None
            } else if let Some(p) = rhs.strip_prefix('p') {
                Some(AttachmentHost::Player {
                    player: PlayerId(parse_u8(p)),
                })
            } else {
                Some(AttachmentHost::Object(resolve_obj(g, rhs)))
            };
            assert_eq!(obj.attached_to, want, "{raw}");
        }
        "phased" => assert_eq!(obj().phased_out.is_some(), parse_bool(rhs), "{raw}"),
        "depth" => assert_eq!(context().depth, Some(parse_u32(rhs)), "{raw}"),
        "detail" => assert_eq!(context().detail.as_deref(), Some(rhs), "{raw}"),
        "fate" => assert_eq!(json!(context().fate).as_str().unwrap_or("-"), rhs, "{raw}"),
        "instr" => assert_eq!(context().instruction.unwrap().text, rhs, "{raw}"),
        "prompt" => assert_eq!(context().prompt, rhs, "{raw}"),
        "progress" => assert_eq!(serde_json::to_string(&context().progress).unwrap(), rhs),
        "slot_modes" => {
            let slots = context().slots;
            let modes = slots.iter().map(|s| s.mode.as_deref().unwrap_or("-"));
            assert_eq!(modes.collect::<Vec<_>>().join("|"), rhs, "{raw}");
        }
        "title" => assert_eq!(context().name, rhs, "{raw}"),
        "choosing" => {
            let got = g.observe_seat(parse_u8(arg)).view.choosing.map(|c| {
                let mut text = format!("{},{},{}", c.chooser.0, c.member.0, c.picks.len());
                if let Some(f) = c.fate {
                    text.push_str([",k", ",s"][(f == VisiblePickFate::Sacrificed) as usize]);
                }
                for (p, yes) in c.answers {
                    text.push_str(&format!(",{}{}", p.0, if yes { 'y' } else { 'n' }));
                }
                text + ["", ",p"][c.paying as usize]
            });
            assert_eq!(got.as_deref().unwrap_or("-"), rhs, "{raw}");
        }
        // `seen V,O=N`: seat V identifies N cards in seat O's hand.
        "seen" => {
            let (viewer, owner) = arg.split_once(',').expect("seen V,O=N");
            let hand = Zone::Hand {
                owner: PlayerId(parse_u8(owner)),
            };
            let view = g.observe_seat(parse_u8(viewer)).view;
            let seen = view
                .objects
                .iter()
                .filter(|o| o.zone == hand && o.names.is_some());
            assert_eq!(seen.count(), parse_u32(rhs) as usize, "{raw}");
        }
        // `known V=N/O:P,…`: seat V knows N searched cards in hands (CR 701.23a)
        // and the cards at owner O’s library positions P (CR 401.5, 701.20e); none is empty.
        "known" => {
            let view = g.observe_seat(parse_u8(arg)).view;
            let rows = view.known_library_positions.iter();
            let pos: Vec<_> = rows
                .map(|r| format!("{}:{}", r.library_owner.0, r.position))
                .collect();
            let got = format!("{}/{}", view.known_searched_hand.len(), pos.join(","));
            assert_eq!(got, rhs, "{raw}");
        }
        "hand" | "gy" | "exile" | "lib" | "lib_order" => {
            let owner = PlayerId(if key == "exile" { 0 } else { parse_u8(arg) });
            let library = g
                .state
                .rules
                .libraries
                .get(&owner)
                .cloned()
                .unwrap_or_default();
            let zone = match key {
                "lib_order" => {
                    let want: Vec<_> = parse_u32_list(rhs).into_iter().map(CardId).collect();
                    return assert_eq!(library, want, "{raw}");
                }
                "lib" => return assert_eq!(library.len(), parse_u32(rhs) as usize, "{raw}"),
                "hand" => Zone::Hand { owner },
                "gy" => Zone::Graveyard { owner },
                _ => Zone::Exile,
            };
            let count = g.state.rules.objects.values().filter(|o| o.zone == zone);
            assert_eq!(count.count(), parse_u32(rhs) as usize, "{raw}");
        }
        "stack" | "triggers" => {
            let rules = &g.state.rules;
            let triggered = |s: &&StackInstance| matches!(s.kind, StackKind::Triggered { .. });
            let count = match key {
                "stack" => rules.stack.len(),
                _ => rules.stack.iter().filter(triggered).count() + rules.pending_triggers.len(),
            };
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        // `ability V=<card>/<source|->`: the top entry's ability as seat V sees it: the
        // card that prints it, and its source when that is another card (CR 113.7a).
        "ability" => {
            let mut stack = g.observe_seat(parse_u8(arg)).view.stack;
            let row = stack.pop().unwrap().ability.unwrap();
            let (card, source) = rhs.split_once('/').expect("card/source");
            assert_eq!(Some(&*row.oracle_id), permission(card), "{raw}");
            assert_eq!(row.source_oracle_id.as_deref(), permission(source), "{raw}");
        }
        // `reads V=<role:c|role:pS|stack:c|amount:N|…:!|…:Grizzly Bears 3/3,…|->`: seat V's event reads
        // of the top entry (CR 603.3b), a stack read by its spell's card; one gone as `!` or what it `was`.
        "reads" => {
            let viewer = PlayerId(parse_u8(arg));
            let stack = g.observe_seat(viewer.0).view.stack;
            let card = |h: &str| {
                let row = stack.iter().find(|e| json!(e.handle) == h);
                let spell = row.and_then(|e| e.spell.clone());
                let h = spell.unwrap_or(ObjectHandle(h.into()));
                g.resolve_handle(viewer, &h).unwrap().card.0
            };
            let got: Vec<_> = (stack.last().unwrap().event_reads.iter())
                .map(|read| {
                    let v = json!(read);
                    let w = &v["was"];
                    let at = match (&v["gone"], &v["player"], v.get("object").or(v.get("stack"))) {
                        _ if w.is_object() => {
                            format!("{} {}/{}", w["name"], w["power"], w["toughness"])
                        }
                        (serde_json::Value::Bool(true), ..) => "!".into(),
                        (_, serde_json::Value::Number(p), _) => format!("p{p}"),
                        (.., Some(h)) => card(h.as_str().unwrap()).to_string(),
                        _ => v["amount"].to_string(),
                    };
                    let label = v.get("role").unwrap_or(&v["kind"]).as_str().unwrap();
                    format!("{label}:{at}").replace('"', "")
                })
                .collect();
            assert!(got.iter().eq(values(rhs)), "{raw}: {got:?}");
        }
        // `receipt V=<action:name|remove:N kind|put:N kind|loyalty:N|life:N|->`: seat V's
        // paid costs of the top entry; `src` is its own source, `~` an object V can't name.
        "receipt" => {
            let stack = g.observe_seat(parse_u8(arg)).view.stack;
            let (v, mut got) = (json!(stack.last().unwrap().paid_costs), vec![]);
            let t = |v: &serde_json::Value| v.to_string().replace('"', "");
            for o in v["objects"].as_array().into_iter().flatten() {
                let named = ["", "~"][o["handle"].is_null() as usize].to_owned() + &t(&o["name"]);
                let who = if o["source"] == true { "src" } else { &named };
                got.push(format!("{}:{who}", t(&o["action"])));
            }
            for c in v["counters"].as_array().into_iter().flatten() {
                let verb = if c["removed"] == false {
                    "put"
                } else {
                    "remove"
                };
                let kind = c["counter"].get("name").unwrap_or(&c["counter"]);
                got.push(format!("{verb}:{} {}", t(&c["count"]), t(kind)));
            }
            for k in ["loyalty", "life"].into_iter().filter(|k| !v[*k].is_null()) {
                got.push(format!("{k}:{}", t(&v[k])));
            }
            assert_eq!(got.join("|"), rhs.trim_start_matches('-'), "{raw}");
        }
        "tok" => {
            let mut parts = arg.splitn(2, ':');
            let (seat, name) = (parts.next().unwrap(), parts.next());
            let count = g.tokens(parse_u8(seat), name).len();
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        "player_kw" => {
            let got = &g.observe_seat(0).view.players[parse_u8(arg) as usize].keywords;
            assert!(got.iter().cloned().eq(kw_wire(rhs)));
        }
        "kw" => {
            let mut got = g.current_keywords(resolve_obj(g, arg));
            got.sort();
            let mut want = keywords(rhs);
            want.sort();
            assert_eq!(got, want, "{raw}");
        }
        "blocks" => {
            let attacker = resolve_obj(g, rhs.trim_start_matches('!'));
            let can = g.can_block(obj().id, attacker);
            assert_eq!(can, !rhs.starts_with('!'), "{raw}");
        }
        "kw_changes" | "qualities" | "level" | "prepared" | "statics" => {
            let view = g.observe_seat(0).view;
            let handle = g.handle_for(view.viewer, resolve_obj(g, arg)).unwrap();
            let row = view.objects.iter().find(|o| o.handle == handle).unwrap();
            if key == "statics" {
                let indices: Vec<_> = row.statics.iter().map(|s| s.index).collect();
                assert_eq!(indices, parse_u32_list(rhs), "{raw}");
            } else if key == "prepared" {
                assert_eq!(row.designations.prepared, parse_bool(rhs), "{raw}");
            } else if key == "level" {
                let expected = (rhs != "-").then(|| parse_u8(rhs));
                assert_eq!(row.designations.class_level, expected, "{raw}");
            } else if key == "qualities" {
                let changes = row.keyword_changes.as_ref();
                let lost = changes.map_or(&[][..], |c| &c.lost_qualities);
                let rows = [&row.protection_qualities[..], lost];
                for (got, want) in rows.iter().zip(rhs.split('/')) {
                    let names = got.iter().map(String::as_str);
                    assert!(names.eq(values(want)), "{raw}");
                }
            } else if let Some(changes) = &row.keyword_changes {
                let (gained, lost) = rhs.split_once('/').expect("gained/lost");
                assert!(changes.gained.iter().cloned().eq(kw_wire(gained)), "{raw}");
                assert!(changes.lost.iter().cloned().eq(kw_wire(lost)), "{raw}");
            } else {
                assert_eq!(rhs, "-", "{raw}");
            }
        }
        "has_kw" | "no_kw" => {
            let got = g.current_keywords(resolve_obj(g, arg));
            assert_eq!(got.contains(&parse_keyword(rhs)), key == "has_kw", "{raw}");
        }
        "col" | "mana_abils" => {
            let c = resolve_obj(g, arg);
            let got = match key {
                "col" => g.characteristics(c).unwrap().colors,
                _ => g.mana_abilities(c).unwrap(),
            };
            assert_eq!(got, colors(), "{raw}");
        }
        // `mv O=N`: O's mana value (CR 202.3).
        "mv" => {
            let got = g.characteristics(resolve_obj(g, arg)).unwrap();
            let want = Quantity::from(parse_i64(rhs));
            assert_eq!(got.printed_mana_value(), want, "{raw}");
        }
        "mana" => {
            let mut want = BTreeMap::new();
            if rhs != "-" {
                for entry in items(rhs) {
                    let (c, n) = entry.split_once(':').expect("mana C:N");
                    want.insert(parse_color(c), Quantity::from(parse_i64(n)));
                }
            }
            let pool: BTreeMap<Color, Quantity> = g.state.rules.players[usize::from(parse_u8(arg))]
                .mana
                .iter()
                .filter_map(|(c, n)| (*n > Quantity::zero()).then_some((*c, n.clone())))
                .collect();
            assert_eq!(pool, want, "{raw}");
        }
        "subtypes" => {
            let got = g.characteristics(resolve_obj(g, arg)).unwrap().subtypes;
            assert_eq!(got, values(rhs).collect::<Vec<_>>(), "{raw}");
        }
        "has_type" | "kind" => {
            let kind: CardKind = serde_json::from_value(json!(rhs.to_ascii_lowercase()))
                .unwrap_or_else(|_| panic!("unknown CardKind {rhs:?}"));
            let c = g.characteristics(resolve_obj(g, arg)).unwrap();
            let exact = (c.kind, c.additional_types.as_slice()) == (kind, &[][..]);
            let ok = if key == "kind" {
                exact
            } else {
                c.has_type(kind)
            };
            assert!(ok, "{raw}");
        }
        "no_pt" => {
            let c = g.characteristics(resolve_obj(g, arg)).unwrap();
            let none = c.power.is_none() && c.toughness.is_none();
            assert_eq!(none, parse_bool(rhs), "{raw}");
        }
        "monarch" => {
            let want = (rhs != "-").then(|| PlayerId(parse_u8(rhs)));
            assert_eq!(g.state.rules.monarch, want, "{raw}");
        }
        "can_act_grant" => assert_eq!(granted_action(g, arg).is_some(), parse_bool(rhs), "{raw}"),
        "can_cast" | "can_cast_back" | "can_cast_down" | "can_exile_hand" | "can_cast_grant"
        | "can_land" | "can_mana" | "can_act" | "can_face_up" | "can_face_up_cost" => {
            let action = priority_action(g, &key[4..], arg);
            let candidate = Candidate::Action { action };
            if let Some((text, rest)) = rhs.split_once('=') {
                let mut next = g.fork();
                let d = next.req();
                let ctx = next.observe_seat(d.player.0).decision_context.unwrap();
                let label = &ctx.candidates[d.index(&candidate).unwrap() as usize];
                let rest = if let Some((cost, name)) = rest.split_once('@') {
                    assert_eq!(
                        label.permission_oracle_id.as_deref(),
                        permission(name),
                        "{raw}"
                    );
                    cost
                } else {
                    rest
                };
                let (mana, terms) = rest.split_once('=').unwrap_or((rest, ""));
                assert_eq!(label.text, text, "{raw}");
                let mana = (mana != "-").then(|| parse_mana_cost(mana));
                assert_eq!(label.mana, mana, "{raw}");
                assert_eq!(label.terms.join("|"), terms, "{raw}");
            } else {
                let offered = g.next_test_decision().index(&candidate).is_some();
                assert_eq!(offered, parse_bool(rhs), "{raw}");
            }
        }
        "offer_to" => {
            use {decision_context::PickRoute, mtg_contracts::kir::Destination as D};
            let got = match g.pick_route() {
                None => "-".into(),
                Some(PickRoute::TappedRestHand) => "battlefield+tapped/hand".into(),
                Some(PickRoute::To(D::OwnerHand)) => "hand".into(),
                Some(PickRoute::To(D::OneTappedRestOwnerHand)) => "one_tapped_rest_hand".into(),
                Some(PickRoute::To(D::Battlefield { tapped, .. })) => {
                    format!("battlefield{}", if *tapped { "+tapped" } else { "" })
                }
                Some(PickRoute::To(to)) => format!("{to:?}"),
            };
            assert_eq!(got, rhs, "{raw}");
        }
        "cost" => assert_eq!(top().payment.total, parse_mana_cost(rhs), "{raw}"),
        "paid" => assert_eq!(
            top().payment.paid,
            (rhs != "-").then(|| parse_mana_cost(rhs)),
            "{raw}"
        ),
        "reason" => {
            let d = g.next_test_decision();
            let kind = rhs.split_once(':').map_or(rhs, |(seat, kind)| {
                assert_eq!(d.player, PlayerId(parse_u8(seat)), "{raw}: {d:?}");
                kind.trim()
            });
            let ok = match kind {
                "Priority" => matches!(d.reason, Reason::Priority),
                "Attackers" => matches!(d.reason, Reason::Attackers),
                "Blockers" => matches!(d.reason, Reason::Blockers),
                "Targets" => matches!(d.reason, Reason::Targets { .. }),
                "Pay" => matches!(&d.shape, Shape::Pay { life, .. }
                    if arg.is_empty() || *life == (arg != "-").then(|| Quantity::from(parse_i64(arg)))),
                "AdditionalCosts" => matches!(d.reason, Reason::AdditionalCosts),
                "Modes" | "ChooseModes" => matches!(d.reason, Reason::ChooseModes),
                "OptionalEffect" => matches!(d.reason, Reason::OptionalEffect),
                "SearchLibrary" => matches!(d.reason, Reason::SearchLibrary),
                "SearchSplitBattlefield" => matches!(d.reason, Reason::SearchSplitBattlefield),
                "ChooseInspected" => matches!(d.reason, Reason::ChooseInspected),
                "SeparatePiles" => matches!(d.reason, Reason::SeparatePiles),
                "ResolveCardChoice" => matches!(d.reason, Reason::ResolveCardChoice),
                "ResolveObjectChoice" => matches!(d.reason, Reason::ResolveObjectChoice),
                "ResolveEntityChoice" => matches!(d.reason, Reason::ResolveEntityChoice),
                "ResolveDiscard" => matches!(d.reason, Reason::ResolveDiscard),
                "OrderTriggers" => matches!(d.reason, Reason::OrderTriggers),
                "OrderCosts" => matches!(d.reason, Reason::OrderCosts),
                "Discard" => matches!(d.reason, Reason::Discard),
                "LibraryPartitionBottom" | "LibraryPartitionGraveyard" => {
                    use mtg_core::LibraryPartitionEnd as D;
                    let want = if kind == "LibraryPartitionBottom" {
                        D::Bottom
                    } else {
                        D::Graveyard
                    };
                    matches!(d.reason, Reason::LibraryPartition { destination } if destination == want)
                }
                "OrderLibraryTop" => matches!(d.reason, Reason::OrderLibraryTop),
                "OrderLibraryBottom" => matches!(d.reason, Reason::OrderLibraryBottom),
                "ManaColor" => matches!(&d.reason, Reason::ManaColor { amount, .. }
                    if arg.is_empty() || *amount == (arg != "-").then(|| Quantity::from(parse_i64(arg)))),
                "AnnounceX" => matches!(d.reason, Reason::AnnounceX),
                "Mana" => matches!(d.reason, Reason::Mana { .. }),
                "ManaCostChoices" => matches!(d.reason, Reason::ManaCostChoices),
                "ChooseValue" => matches!(d.reason, Reason::ChooseValue { .. }),
                "SacrificeCost" => matches!(d.reason, Reason::SacrificeCost),
                "ChosenObjectCost" => matches!(d.reason, Reason::ChosenObjectCost { .. }),
                "CounterRemovalCost" => matches!(d.reason, Reason::CounterRemovalCost { .. }),
                "Replacement" => matches!(d.reason, Reason::Replacement { .. }),
                "EntryAttachment" => matches!(d.reason, Reason::EntryAttachment),
                "CommanderReturn" => matches!(d.reason, Reason::CommanderReturn { .. }),
                _ => panic!("unknown reason {kind:?} in {raw:?}"),
            };
            assert!(ok, "{raw}: got {:?}", d.reason);
        }
        "offer_objs" => {
            let d = g.next_test_decision();
            let want: Vec<ObjectId> = resolve_card_list(g, rhs)
                .into_iter()
                .map(|c| g.obj(c))
                .collect();
            assert_eq!(d.objects_offered(), want, "{raw}");
        }
        "offer_modes" | "offer_count" => {
            let d = g.next_test_decision();
            let n = [d.candidates.len(), d.mode_answers().len()][(key == "offer_modes") as usize];
            assert_eq!(n, parse_u32(rhs) as usize, "{raw}");
        }
        "chosen_costs" | "stack_cast" => {
            let mut next = g.fork();
            next.req();
            let view = next.observe_seat(parse_u8(arg)).view;
            let entry = view.stack.last().expect("empty stack");
            if key == "stack_cast" {
                let (route, name) = rhs.split_once('@').unwrap();
                let cast = ["-", "flashback"][entry.flashback as usize];
                assert_eq!(cast, route, "{raw}");
                let by = entry.permission_oracle_id.as_deref();
                assert_eq!(by, permission(name), "{raw}");
            } else {
                let chosen = entry.declared.as_deref().unwrap();
                assert_eq!(
                    chosen.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
                    rhs.split('|').collect::<Vec<_>>(),
                    "{raw}"
                );
            }
        }
        "offer_submit" => {
            let mut next = g.fork();
            let player = next.req().player;
            let ctx = next.observe_seat(player.0).decision_context.unwrap();
            assert_eq!(ctx.submit.is_some(), parse_bool(rhs), "{raw}");
        }
        "offer_cost" => {
            let mut next = g.fork();
            let d = next.req();
            let (want_id, want_mana) = match rhs.split_once('=') {
                Some((id, m)) => (id.trim(), Some(parse_mana_cost(m))),
                None => (rhs, None),
            };
            let seen = next.observe_seat(d.player.0);
            let offered = seen.decision.unwrap().candidates;
            assert!(
                matches!(offered.as_slice(), [Candidate::CastOption { label, mana, .. }]
                if names(label, want_id) && (want_mana.is_none() || *mana == want_mana)),
                "{raw}: got {offered:?}"
            );
            let label = &seen.decision_context.unwrap().candidates[0];
            assert!(
                label.source.is_none() && want_mana.is_none_or(|m| label.mana.as_ref() == Some(&m))
            );
        }
        "offer_slot" => {
            let d = g.next_test_decision();
            let idx = parse_u32(arg) as usize;
            let needed = |rows: &Vec<Vec<u32>>| rows[idx].len() as u32;
            let offered = match &d.shape {
                Shape::Pick { slots, .. } => (slots[idx].min, slots[idx].max),
                Shape::Declare(p) => (p.default.as_ref().map_or(0, needed), p.rows[idx].most),
                other => panic!("{raw}: got {other:?}"),
            };
            let (min_s, max_s) = rhs.split_once("..").expect("min..max");
            assert_eq!(offered, (parse_u32(min_s), parse_u32(max_s)), "{raw}");
        }
        "has_offer" | "no_offer" => {
            let d = g.next_test_decision();
            let cand = parse_target_candidates(g, rhs).remove(0);
            let present = d.index(&cand).is_some();
            assert_eq!(present, key == "has_offer", "{raw}: {d:?}");
        }
        "private" => {
            let chooser = parse_u8(arg);
            let want_cards = parse_u32(rhs) as usize;
            let d = g.next_test_decision();
            assert_eq!(d.player, PlayerId(chooser), "{raw}");
            for seat in g.live_players().into_iter().map(|p| p.0) {
                let o = g.observe_seat(seat);
                let lib_n = o
                    .view
                    .objects
                    .iter()
                    .filter(|obj| matches!(obj.zone, Zone::Library { .. }))
                    .count();
                if seat == chooser {
                    assert_eq!(lib_n, want_cards, "{raw}: chooser library count");
                    assert!(o.decision.is_some(), "{raw}: chooser missing decision");
                } else {
                    assert_eq!(lib_n, 0, "{raw}: seat {seat} leaked library");
                    assert!(o.decision.is_none(), "{raw}: seat {seat} saw decision");
                }
            }
        }
        "shuffles" => {
            let seat = usize::from(parse_u8(arg));
            let got = g.state.rules.match_state.as_ref().unwrap().library_shuffles[seat];
            assert_eq!(got, u64::from(parse_u32(rhs)), "{raw}");
        }
        "live" => assert_eq!(g.is_live(PlayerId(parse_u8(arg))), parse_bool(rhs), "{raw}"),
        "step" => assert_eq!(g.state.rules.turn.step, parse_step(rhs), "{raw}"),
        "turn" => {
            let expected = u64::from(parse_u32(rhs));
            assert_eq!(g.state.rules.turn.number, expected, "{raw}");
        }
        "face_down" => {
            let obj = obj();
            // CR 708.2, 406.3: a face-down permanent or spell, or exiled card.
            let face_down = obj.face_down.is_some() || obj.exiled_face_down.is_some();
            assert_eq!(face_down, parse_bool(rhs), "{raw}");
        }
        "transforms" => assert_eq!(obj().transforms, parse_u32(rhs), "{raw}"),
        _ => panic!("unknown expectation {raw:?}"),
    }
}
