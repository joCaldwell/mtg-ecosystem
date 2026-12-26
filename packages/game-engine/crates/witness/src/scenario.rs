//! Compact declarative scenario runner for card witnesses.
//!
//! - `parse`: board, script, and expectation token parsing and card/target resolution.
//! - `cmd`: script command execution (`run_cmd`) and driver stepping helpers.
//! - `check`: state, view, stack, and offer expectations (`check_one`).
//!
//! Board specs (`;` separated):
//!   `<owner>[><ctrl>]<B|H|G|E|C|L>[!] <Card Name>[*<N>]`
//!   `players=<2..6>` (4 if absent), `step=<Step>`, `life <seat>=<N>`, `seed=<byte>`, `libs <Name>*<N>`,
//!   `empty`, `any`, `unstarted`, `trace=<Off|Compact|Stream|Detailed>`, `profile=<name>`
//!
//! Script commands (`;` separated):
//!   One-shot: `play <c> [x=N] [t=...] [pay=...] [prio|check]`, `use <c>[.<idx>] [...]`
//!   Actions:  `cast <c>`, `cast_back <c>`, `cast_down <c>`, `cast_grant <c>[.back][@<src>]`,
//!             `face_up <c>`, `exile_hand <c>`, `unlock_left|unlock_right <c>`, `land <c>[@<src>]`, `land_back <c>`, `act <c>[.<idx>]`, `act_grant <c>`, `mana <c>`
//!   Answers:  `x <N>`, `num <N>`, `t <p0|c|s0|->,...`, `pay [c1,c2,...]`, `reserve <c,..|->`, `finish`,
//!             `finish_undo`, `cancel`, `back`, `opt <y|n>`, `flag <accept|decline|keep|mulligan|cmd|dest>`,
//!             `hyb <W|U|B|R|G|life|2>,...`, `col <W|U|B|R|G>`, `cols <W,U,...>` (split: one unit each),
//!             `div <t>,...|=` (one unit per listed target, or `ctr:<kind>`; `=` takes the offered defaults),
//!             `pick <i1,i2|->`, `pickc <c1,c2|->`, `pickp <s1,...>`, `ctype <Type>`, `mode <i1,...>`,
//!             `order <i1,...>`, `orderc <c1,...>`, `inst <i>`, `add_cost <i|->`
//!   Stepping: `pass [N]`, `choice`, `to <Step>`, `to_main <s>`, `to_turn <s>`, `to_choice`, `to_pending`, `to_player_kw <s>`,
//!             `atk <c>-><seat>,...|-`, `blk <b>-><a|->,...|-`, `refuse <pairs>`, `dmg_dist <c>=<N>,...`,
//!             `settle`, `settle_stack`, `settle_order`, `next_turn`, `concede <s>`, `restore`, `recover`,
//!             `leaves` (try each player leaving now: play goes on and can be saved), `chk <expectation>`
//!
//! Expectations (`;` separated; `<c>` may be a card id or `T0`/`T-1` for tokens):
//!   `life <s>=<N>`, `poison|energy|experience|rad <s>=<N>`, `zone <c>=<B|H0..H3|G0..G3|L0..L3|C0..C3|E|S|gone>`, `pt <c>=<P>/<T>`, `level <c>=<N|->`, `bears <c>=<mark,...|->`, `statics <c>[@<viewer>]=<index[+|-|?],...|->` (its condition holds, doesn't, or no answer), `kept <c>=<answer,...|->`,
//!   `ctr <c>:<kind>=<N>`, `tap <c>=<y|n>`, `dmg <c>=<N>`, `ctrl <c>=<s>`, `inc <c>=<N>`,
//!   `attach <c>=<t|p0|->`, `phased <c>=<y|n>`, `hand <s>=<N>`, `gy <s>=<N>`, `lib <s>=<N>`, `exile=<N>`,
//!   `stack=<N>`, `triggers=<N>`, `trigger_origin <s>=<rule/name|room/dungeon/room>`, `reads <s>=<role:c,…|->`, `tok <s>[:<Name>]=<N>`, `kw <c>=<k1,k2|->`, `player_kw <s>=<k1,k2|->`, `has_kw <c>=<k>`, `no_kw <c>=<k>`,
//!   `qualities <c>=<name,...|->[/<lost>]`, `blocks <blocker>=<attacker|!attacker>`, `kw_changes <c>=<gained>/<lost>` (comma lists, `-` for empty), or `kw_changes <c>=-` for no change,
//!   `col <c>=<W,U,...|->`, `mana <s>=<R:2,G:1|->`, `mana_abils <c>=<W,U|->`, `subtypes <c>=<s1,s2|->`,
//!   `has_type <c>=<Kind>`, `kind <c>=<Kind>`, `no_pt <c>=y`, `monarch=<s|->`, `marks <s>=<name[:N],...|->`,
//!   `can_cast[_grant] <c>=<y|n|text=[X…]mana[~less][=term|term][@name|-]>`, `stack_cast <seat>=<flashback|->@name|-`,
//!   `can_cast_back <c>=<y|n>`, `can_cast_down <c>=<y|n>`, `offer_to=<zone>[+tapped][/<rest>]|-`,
//!   `can_face_up <c>=<y|n>`, `can_exile_hand <c>=<y|n>`, `can_land <c>[@<src>]=<y|n>`, `can_act <c>[.<i>]=<y|n>`, `can_act_grant <c>=<y|n>`, `can_mana <c>=<y|n>`,
//!   `live <s>=<y|n>`, `step=<Step>`, `turn=<N>`, `face_down <c>=<y|n>`, `transforms <c>=<N>`,
//!   `cost=<G>[+<C,C>]`, `paid=<G>[+<C,C>|-]`, `reason=[<s>:]<Reason>`, `cancel=<y|n>`, `back=<targets|announcement|->`, `reason <life|->=Pay`, `offer_objs=<c1,c2|->`,
//!   `target_prices=<c>:<G>[+<C,C>][!] …` (each target's whole price, `!` where it can't be paid),
//!   `stopped <s>=<cards|->/<abilities|->[|…]` (a row for each rule that forbids casts and abilities) or `-`,
//!   `bans <c>=<source>/<All|NonMana>[|…]` (the rules that switch off its abilities, as another seat sees them) or `-`,
//!   `must <s>=<requirement>[|…]` (what the declaration asked of that seat requires of each creature),
//!   `written <c>=<line> / <line>…|-` (the written abilities a copy or a face-down permanent is shown to have besides its printed ones),
//!   `x_max=<N|->`, `offer_count=<N>`, `offer_modes=<N>`, `offer_cost=<id>[=<G>[+<C,C>]]`, `offer_slot <i>=<min>..<max>`,
//!   `choosing V=C,M,N[,k|s][,2y,3n][,0=<word>][,p]`, `has_offer=<cand>`, `no_offer=<cand>`, `private <s>=<N>`, `sees <s>:<c>=<y|n>`, `shuffles <s>=<N>`

pub(crate) mod check;
mod cmd;
mod parse;

use mtg_contracts::Quantity;
use mtg_core::testkit::*;

use check::check_one;
use cmd::run_cmd;
use parse::{parse_i64, parse_placement_head, parse_step, parse_u8, parts, split_count, split_eq};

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
    let mut lib_seats = std::collections::BTreeSet::new();
    let mut players = 4;

    for raw in parts(board) {
        if raw == "any" {
            any_tier = true;
        } else if raw == "unstarted" {
            unstarted = true;
        } else if raw == "empty" {
            empty = true;
        } else if let Some(s) = raw.strip_prefix("players=") {
            players = usize::from(parse_u8(s));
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
                lib_seats.insert(owner);
            }
            placements.push((owner, ctrl, zone, is_cmd, name, count));
        }
    }

    let mut b = if cards.is_empty() {
        Board::witness(profile)
    } else {
        Board::from_catalog(crate::prepared_catalog(cards, !any_tier), profile)
    }
    .players(players)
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
    } else if !lib_seats.is_empty() {
        for seat in (0..players as u8).filter(|seat| !lib_seats.contains(seat)) {
            for _ in 0..4 {
                b = b.library_card("Island", seat);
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

/// Run a full witness scenario: `setup`, `exec`, `check`, and `checked_recoverable`.
#[track_caller]
pub fn run(cards: &[&str], board: &str, script: &str, expected: &str) -> Game {
    let unsupplied = mtg_core::unsupplied_facts;
    let before = unsupplied();
    let mut g = setup(cards, board);
    exec(&mut g, script);
    check(&g, expected);
    g.checked_recoverable();
    assert_eq!(unsupplied(), before, "a card asked a fact its reader lacks");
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
