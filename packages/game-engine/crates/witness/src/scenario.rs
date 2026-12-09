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
//!             `face_up <c>`, `land <c>`, `land_back <c>`, `act <c>[.<idx>]`, `mana <c>`
//!   Answers:  `x <N>`, `num <N>`, `t <p0|c|s0|->,...`, `pay [c1,c2,...]`, `finish`, `finish_undo`,
//!             `opt <y|n>`, `flag <accept|decline|keep|mulligan|cmd|dest>`,
//!             `hyb <W|U|B|R|G|life|2>,...`, `col <W|U|B|R|G>`, `cols <W,U,...>`,
//!             `pick <i1,i2|->`, `pickc <c1,c2|->`, `pickp <s1,...>`, `mode <i1,...>`,
//!             `order <i1,...>`, `orderc <c1,...>`, `inst <i>`, `add_cost <i|->`
//!   Stepping: `pass [N]`, `choice`, `to <Step>`, `to_main <s>`, `to_turn <s>`,
//!             `atk <c>-><seat>,...|-`, `blk <b>-><a|->,...|-`,
//!             `settle`, `settle_stack`, `settle_order`, `next_turn`, `concede <s>`, `restore`, `recover`
//!
//! Expectations (`;` separated):
//!   `life <s>=<N>`, `poison <s>=<N>`, `zone <c>=<B|H0..H3|G0..G3|L0..L3|C0..C3|E|S>`, `pt <c>=<P>/<T>`,
//!   `ctr <c>:<kind>=<N>`, `tap <c>=<y|n>`, `dmg <c>=<N>`, `ctrl <c>=<s>`,
//!   `attach <c>=<t|p0|->`, `phased <c>=<y|n>`, `hand <s>=<N>`, `gy <s>=<N>`, `lib <s>=<N>`,
//!   `stack=<N>`, `tok <s>[:<Name>]=<N>`, `kw <c>=<k1,k2|->`, `has_kw <c>=<k>`, `no_kw <c>=<k>`,
//!   `col <c>=<W,U,...|->`, `mana <s>=<R:2,G:1|->`, `mana_abils <c>=<W,U|->`, `subtypes <c>=<s1,s2|->`,
//!   `has_type <c>=<Kind>`, `kind <c>=<Kind>`, `no_pt <c>=y`, `monarch=<s|->`, `can_cast <c>=<y|n>`, `can_act <c>[.<i>]=<y|n>`,
//!   `can_mana <c>=<y|n>`, `live <s>=<y|n>`, `step=<Step>`, `turn=<N>`,
//!   `face_down <c>=<y|n>`, `transforms <c>=<N>`
use mtg_contracts::{CardFace, Color, HybridPayment, KeywordAbility, Quantity, kir::CounterKind};
use mtg_core::testkit::*;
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

    let catalog = if any_tier {
        crate::catalog(cards)
    } else {
        crate::catalog_executes(cards)
    };
    let mut b = Board::from_catalog(catalog, profile).step(step).seed(seed);
    for (seat, amount) in lives {
        b = b.life(PlayerId(seat), Quantity::from(amount));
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

fn parts(spec: &str) -> impl Iterator<Item = &str> {
    spec.split(';').map(str::trim).filter(|s| !s.is_empty())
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
                    object: g.obj(parse_u32(tok)),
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
                    object: g.obj(parse_u32(tok)),
                }
            }
        })
        .collect()
}

fn parse_u32_list(s: &str) -> Vec<u32> {
    if s.trim() == "-" {
        return Vec::new();
    }
    s.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(parse_u32)
        .collect()
}

#[track_caller]
fn run_driver_cmd(g: &mut Game, is_ability: bool, args: &str) {
    let mut tokens = args.split_whitespace();
    let head = tokens.next().expect("missing card id in play/use");
    let (card, abil) = if is_ability {
        match head.split_once('.') {
            Some((c, i)) => (parse_u32(c), Some(parse_u32(i))),
            None => (parse_u32(head), Some(0)),
        }
    } else {
        (parse_u32(head), None)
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
            lands = Some(parse_u32_list(v));
        } else if matches!(tok, "prio" | "resolve" | "check") {
            mode = tok;
        } else {
            panic!("unknown play/use arg {tok:?}");
        }
    }
    let mut driver = match abil {
        Some(idx) => g.play_ability(card, idx),
        None => g.play_spell(card),
    };
    if let Some(v) = x {
        driver = driver.x(v);
    }
    if let Some(t) = targets {
        driver = driver.targets(t);
    }
    let lands_ref = lands.as_deref();
    if let Some(l) = lands_ref {
        driver = driver.pay(l);
    }
    match mode {
        "prio" => driver.to_priority(),
        "check" => driver.resolve_checked(),
        _ => driver.resolve(),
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

#[track_caller]
fn run_cmd(g: &mut Game, raw: &str) {
    let (cmd, rest) = raw
        .split_once(' ')
        .map_or((raw, ""), |(c, r)| (c, r.trim()));
    match cmd {
        "play" => run_driver_cmd(g, false, rest),
        "use" => run_driver_cmd(g, true, rest),
        "cast" => Driver::cast(g, CardId(parse_u32(rest))),
        "cast_back" => Driver::action(
            g,
            Action::CastBackFace {
                card: g.obj(parse_u32(rest)),
            },
        ),
        "cast_down" => Driver::action(
            g,
            Action::CastFaceDown {
                card: g.obj(parse_u32(rest)),
            },
        ),
        "cast_grant" => {
            let (card_part, source) = match rest.split_once('@') {
                Some((c, s)) => (c, Some(g.obj(parse_u32(s)))),
                None => (rest, None),
            };
            let (c, face) = match card_part.split_once('.') {
                Some((c, "back")) => (parse_u32(c), CardFace::Back),
                Some((c, "front")) => (parse_u32(c), CardFace::Front),
                _ => (parse_u32(card_part), CardFace::Front),
            };
            Driver::action(
                g,
                Action::CastGranted {
                    card: g.obj(c),
                    face,
                    source,
                },
            );
        }
        "face_up" => Driver::action(
            g,
            Action::TurnFaceUp {
                object: g.obj(parse_u32(rest)),
            },
        ),
        "land" => Driver::action(
            g,
            Action::PlayLand {
                object: g.obj(parse_u32(rest)),
            },
        ),
        "land_back" => Driver::action(
            g,
            Action::PlayLandBackFace {
                object: g.obj(parse_u32(rest)),
            },
        ),
        "act" => {
            let (c, i) = match rest.split_once('.') {
                Some((c, i)) => (parse_u32(c), parse_u32(i)),
                None => (parse_u32(rest), 0),
            };
            g.activate(c, i);
        }
        "mana" => {
            let obj = g.obj(parse_u32(rest));
            let d = g.req();
            let ans = match d.reason {
                Reason::Mana { .. } => d.activate_mana(obj),
                _ => d
                    .pick_one(&Candidate::Action {
                        action: Action::ActivateMana { object: obj },
                    })
                    .unwrap(),
            };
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
            let cands = parse_target_candidates(g, rest);
            let picks = match &d.shape {
                Shape::Pick { slots, .. } if slots.len() > 1 && cands.len() == slots.len() => {
                    cands.iter().map(|c| vec![d.index(c).unwrap()]).collect()
                }
                _ => vec![cands.iter().map(|c| d.index(c).unwrap()).collect()],
            };
            g.reply(&d, Answer::Pick { picks });
        }
        "pay" => {
            if rest.is_empty() {
                g.finish_pay().to_priority();
            } else {
                let lands = parse_u32_list(rest);
                Driver::pay(g, &lands);
            }
        }
        "finish" | "finish_undo" => {
            let d = next_checked(g);
            g.reply(
                &d,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: cmd == "finish_undo",
                    },
                },
            );
            g.complete_test_mana();
        }
        "opt" => {
            let d = next_checked(g);
            let flag = if parse_bool(rest) {
                Flag::Accept
            } else {
                Flag::Decline
            };
            g.reply(&d, d.pick_one(&Candidate::Flag { flag }).unwrap());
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
            let picks: Vec<Vec<u32>> = rest
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|tok| {
                    let payment = match tok {
                        "life" | "P" => HybridPayment::PayTwoLife,
                        "2" => HybridPayment::PayTwoGeneric,
                        c => HybridPayment::Mana(parse_color(c)),
                    };
                    vec![d.index(&Candidate::HybridPayment { payment }).unwrap()]
                })
                .collect();
            g.reply(&d, Answer::Pick { picks });
        }
        "col" | "cols" => {
            let d = next_checked(g);
            let indices: Vec<u32> = rest
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|c| {
                    d.index(&Candidate::Color {
                        color: parse_color(c),
                    })
                    .unwrap()
                })
                .collect();
            g.reply(
                &d,
                Answer::Pick {
                    picks: vec![indices],
                },
            );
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
        "pickc" => {
            let d = next_checked(g);
            let ids: Vec<u32> = parse_u32_list(rest)
                .into_iter()
                .map(|c| d.index(&Candidate::Object { object: g.obj(c) }).unwrap())
                .collect();
            let ans = match d.shape {
                Shape::Order { .. } => Answer::Order { order: ids },
                _ => Answer::Pick { picks: vec![ids] },
            };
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
            let idx = d
                .candidates
                .iter()
                .position(
                    |c| matches!(c, Candidate::Modes { chosen_modes, .. } if *chosen_modes == want),
                )
                .or_else(|| (want.len() == 1).then_some(usize::from(want[0])))
                .unwrap_or_else(|| panic!("mode {want:?} not offered in {d:?}"));
            g.reply(
                &d,
                Answer::Pick {
                    picks: vec![vec![idx as u32]],
                },
            );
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
        "orderc" => {
            let d = next_checked(g);
            let order = parse_u32_list(rest)
                .into_iter()
                .map(|c| d.index(&Candidate::Object { object: g.obj(c) }).unwrap())
                .collect();
            g.reply(&d, Answer::Order { order });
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
            let picks = parse_u32_list(rest);
            g.reply(&d, Answer::Pick { picks: vec![picks] });
        }
        "pass" => {
            let n = if rest.is_empty() { 1 } else { parse_u32(rest) };
            for _ in 0..n {
                Driver::pass(g);
            }
        }
        "req" => {
            let _ = g.req();
        }
        "choice" => {
            g.next_choice();
        }
        "to" => {
            let step = parse_step(rest);
            g.pass_until(|game, d| match step {
                TurnStep::DeclareAttackers => d.reason == Reason::Attackers,
                TurnStep::DeclareBlockers => d.reason == Reason::Blockers,
                _ => game.state.rules.turn.step == step,
            });
        }
        "to_main" => {
            let seat = PlayerId(parse_u8(rest));
            let start_turn = g.state.rules.turn.number;
            let same_start = g.state.rules.turn_owner == seat
                && g.state.rules.turn.step == TurnStep::PrecombatMain;
            g.pass_until(|game, d| {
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
            g.pass_until(|game, d| {
                game.state.rules.turn.number > start_turn
                    && game.state.rules.active == Some(seat)
                    && d.reason == Reason::Priority
                    && game.state.rules.stack.is_empty()
            });
        }
        "atk" => {
            let d = g.pass_until(|_, d| d.reason == Reason::Attackers);
            assert_restorable(g);
            let pairs = if rest == "-" {
                Vec::new()
            } else {
                rest.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|pair| {
                        let (c, s) = pair
                            .split_once("->")
                            .unwrap_or_else(|| panic!("bad atk pair {pair:?}"));
                        (g.obj(parse_u32(c)), PlayerId(parse_u8(s)))
                    })
                    .collect()
            };
            g.reply(&d, d.attack(pairs));
        }
        "blk" => {
            let d = g.pass_until(|_, d| d.reason == Reason::Blockers);
            assert_restorable(g);
            let pairs = if rest == "-" {
                Vec::new()
            } else {
                rest.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|pair| {
                        let (b, a) = pair
                            .split_once("->")
                            .unwrap_or_else(|| panic!("bad blk pair {pair:?}"));
                        (g.obj(parse_u32(b)), g.obj(parse_u32(a)))
                    })
                    .collect()
            };
            g.reply(&d, d.block(pairs));
        }
        "settle" => g.settle_and_recover(),
        "settle_stack" => g.settle_stack(),
        "settle_order" => {
            g.resolve_with(|_, d| match d.reason {
                Reason::OrderTriggers => Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                },
                _ => panic!("unexpected decision in settle_order: {d:?}"),
            });
            g.checked_recoverable();
        }
        "next_turn" => {
            g.next_turn();
        }
        "concede" => {
            g.concede(PlayerId(parse_u8(rest))).unwrap();
        }
        "restore" => assert_restorable(g),
        "recover" => g.checked_recoverable(),
        _ => panic!("unknown script command {raw:?}"),
    }
}

#[track_caller]
fn check_one(g: &Game, raw: &str) {
    let (lhs, rhs) = split_eq(raw);
    let (key, arg) = lhs
        .split_once(' ')
        .map_or((lhs, ""), |(k, a)| (k, a.trim()));
    match key {
        "life" => {
            let seat = parse_u8(arg);
            assert_eq!(g.life(seat), Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "poison" => {
            let seat = usize::from(parse_u8(arg));
            assert_eq!(
                g.state.rules.players[seat].poison_counters,
                Quantity::from(parse_i64(rhs)),
                "{raw}"
            );
        }
        "zone" => {
            let card = parse_u32(arg);
            assert_eq!(g.card_zone(card), Some(parse_zone(rhs)), "{raw}");
        }
        "pt" => {
            let card = parse_u32(arg);
            let (p, t) = rhs
                .split_once('/')
                .unwrap_or_else(|| panic!("bad pt {rhs:?}"));
            assert_eq!(
                g.pt(g.obj(card)),
                (Quantity::from(parse_i64(p)), Quantity::from(parse_i64(t))),
                "{raw}"
            );
        }
        "ctr" => {
            let (c, kind) = arg
                .split_once(':')
                .unwrap_or_else(|| panic!("bad ctr arg {arg:?}"));
            assert_eq!(
                g.counters(g.obj(parse_u32(c)), parse_counter(kind)),
                Quantity::from(parse_i64(rhs)),
                "{raw}"
            );
        }
        "tap" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.tapped, parse_bool(rhs), "{raw}");
        }
        "dmg" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.marked_damage, Quantity::from(parse_i64(rhs)), "{raw}");
        }
        "ctrl" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.controller, PlayerId(parse_u8(rhs)), "{raw}");
        }
        "attach" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            let want = if rhs == "-" {
                None
            } else if let Some(p) = rhs.strip_prefix('p') {
                Some(AttachmentHost::Player {
                    player: PlayerId(parse_u8(p)),
                })
            } else {
                Some(AttachmentHost::Object(g.obj(parse_u32(rhs))))
            };
            assert_eq!(obj.attached_to, want, "{raw}");
        }
        "phased" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.phased_out.is_some(), parse_bool(rhs), "{raw}");
        }
        "hand" => {
            assert_eq!(
                g.hand_cards(parse_u8(arg)).len(),
                parse_u32(rhs) as usize,
                "{raw}"
            );
        }
        "gy" => {
            let want = Zone::Graveyard {
                owner: PlayerId(parse_u8(arg)),
            };
            let count = g
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == want)
                .count();
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        "lib" => {
            let seat = PlayerId(parse_u8(arg));
            let count = g.state.rules.libraries.get(&seat).map_or(0, Vec::len);
            assert_eq!(count, parse_u32(rhs) as usize, "{raw}");
        }
        "stack" => {
            assert_eq!(g.state.rules.stack.len(), parse_u32(rhs) as usize, "{raw}");
        }
        "tok" => {
            let (seat, name) = match arg.split_once(':') {
                Some((s, n)) => (parse_u8(s), Some(n)),
                None => (parse_u8(arg), None),
            };
            assert_eq!(g.tokens(seat, name).len(), parse_u32(rhs) as usize, "{raw}");
        }
        "kw" => {
            let mut got = g.current_keywords(g.obj(parse_u32(arg)));
            got.sort();
            let mut want: Vec<KeywordAbility> = if rhs == "-" {
                Vec::new()
            } else {
                rhs.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(parse_keyword)
                    .collect()
            };
            want.sort();
            assert_eq!(got, want, "{raw}");
        }
        "has_kw" => {
            let kw = parse_keyword(rhs);
            assert!(
                g.current_keywords(g.obj(parse_u32(arg))).contains(&kw),
                "{raw}"
            );
        }
        "no_kw" => {
            let kw = parse_keyword(rhs);
            assert!(
                !g.current_keywords(g.obj(parse_u32(arg))).contains(&kw),
                "{raw}"
            );
        }
        "col" => {
            let got = g.characteristics(g.obj(parse_u32(arg))).unwrap().colors;
            let want: Vec<Color> = if rhs == "-" {
                Vec::new()
            } else {
                rhs.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(parse_color)
                    .collect()
            };
            assert_eq!(got, want, "{raw}");
        }
        "mana" => {
            let mut want = BTreeMap::new();
            if rhs != "-" {
                for entry in rhs.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let (c, n) = entry
                        .split_once(':')
                        .unwrap_or_else(|| panic!("bad mana entry {entry:?}"));
                    want.insert(parse_color(c), Quantity::from(parse_i64(n)));
                }
            }
            assert_eq!(g.mana_pool(parse_u8(arg)), want, "{raw}");
        }
        "mana_abils" => {
            let want: Vec<Color> = if rhs == "-" {
                Vec::new()
            } else {
                rhs.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(parse_color)
                    .collect()
            };
            assert_eq!(
                g.mana_abilities(g.obj(parse_u32(arg))).unwrap(),
                want,
                "{raw}"
            );
        }
        "subtypes" => {
            let want: Vec<String> = if rhs == "-" {
                Vec::new()
            } else {
                rhs.split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            assert_eq!(
                g.characteristics(g.obj(parse_u32(arg))).unwrap().subtypes,
                want,
                "{raw}"
            );
        }
        "has_type" => {
            let kind: CardKind =
                serde_json::from_value(serde_json::Value::String(rhs.to_ascii_lowercase()))
                    .unwrap_or_else(|_| panic!("unknown CardKind {rhs:?}"));
            assert!(
                g.characteristics(g.obj(parse_u32(arg)))
                    .unwrap()
                    .has_type(kind),
                "{raw}"
            );
        }
        "kind" => {
            let kind: CardKind =
                serde_json::from_value(serde_json::Value::String(rhs.to_ascii_lowercase()))
                    .unwrap_or_else(|_| panic!("unknown CardKind {rhs:?}"));
            let c = g.characteristics(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(
                (c.kind, c.additional_types.as_slice()),
                (kind, &[][..]),
                "{raw}"
            );
        }
        "no_pt" => {
            let c = g.characteristics(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(
                c.power.is_none() && c.toughness.is_none(),
                parse_bool(rhs),
                "{raw}"
            );
        }
        "monarch" => {
            let want = (rhs != "-").then(|| PlayerId(parse_u8(rhs)));
            assert_eq!(g.state.rules.monarch, want, "{raw}");
        }
        "can_cast" => {
            let card = g.obj(parse_u32(arg));
            let offered = g
                .next_test_decision()
                .index(&Candidate::Action {
                    action: Action::Cast { card },
                })
                .is_some();
            assert_eq!(offered, parse_bool(rhs), "{raw}");
        }
        "can_act" => {
            let (c, i) = match arg.split_once('.') {
                Some((c, i)) => (parse_u32(c), parse_u32(i)),
                None => (parse_u32(arg), 0),
            };
            let action = Action::ActivateAbility {
                object: g.obj(c),
                ability: ActivatedAbilityIdentity::Printed { index: i },
            };
            let offered = g
                .next_test_decision()
                .index(&Candidate::Action { action })
                .is_some();
            assert_eq!(offered, parse_bool(rhs), "{raw}");
        }
        "can_mana" => {
            let action = Action::ActivateMana {
                object: g.obj(parse_u32(arg)),
            };
            let offered = g
                .next_test_decision()
                .index(&Candidate::Action { action })
                .is_some();
            assert_eq!(offered, parse_bool(rhs), "{raw}");
        }
        "live" => {
            assert_eq!(g.is_live(PlayerId(parse_u8(arg))), parse_bool(rhs), "{raw}");
        }
        "step" => {
            assert_eq!(g.state.rules.turn.step, parse_step(rhs), "{raw}");
        }
        "turn" => {
            assert_eq!(
                g.state.rules.turn.number,
                u64::from(parse_u32(rhs)),
                "{raw}"
            );
        }
        "face_down" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.face_down, parse_bool(rhs), "{raw}");
        }
        "transforms" => {
            let obj = g.current(g.obj(parse_u32(arg))).unwrap();
            assert_eq!(obj.transforms, parse_u32(rhs), "{raw}");
        }
        _ => panic!("unknown expectation {raw:?}"),
    }
}
