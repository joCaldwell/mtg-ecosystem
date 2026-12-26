//! Script command execution (`run_cmd`) and driver stepping helpers.

use crate::names;
use mtg_contracts::{CardFace, HybridPayment, Quantity};
use mtg_core::testkit::*;

use super::check::check_one;
use super::parse::{
    items, parse_bool, parse_color, parse_i64, parse_step, parse_target_candidates, parse_targets,
    parse_u8, parse_u32, parse_u32_list, resolve_card_list, resolve_obj, split_eq,
};

/// The answer declaring `attacker->seat` or `blocker->attacker` pairs (`-` for none).
fn declaration(g: &Game, d: &Decision<Rules>, pairs: &str) -> Answer {
    let pairs = items(pairs).filter_map(|pair| pair.split_once("->"));
    let pairs = pairs.map(|(card, to)| (resolve_obj(g, card), to));
    match d.reason {
        Reason::Attackers => d.attack(pairs.map(|(a, s)| (a, PlayerId(parse_u8(s)))).collect()),
        _ => d.block(pairs.map(|(b, a)| (b, resolve_obj(g, a))).collect()),
    }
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

/// Granted activation by offer order (first by default).
pub(super) fn granted_action(g: &Game, card: &str) -> Option<Action<Rules>> {
    let (card, at) = card
        .split_once('.')
        .map_or((card, 0), |(c, i)| (c, parse_u32(i)));
    let id = resolve_obj(g, card);
    g.next_test_decision()
        .candidates
        .into_iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action:
                    a @ Action::ActivateAbility {
                        object,
                        ability: ActivatedAbilityIdentity::Granted { .. },
                    },
            } if object == id => Some(a),
            _ => None,
        })
        .nth(at as usize)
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
pub(super) fn priority_action(g: &Game, cmd: &str, arg: &str) -> Action<Rules> {
    // `@<src>` names the permission a play uses.
    let (arg, under) = match arg.split_once('@') {
        Some((card, source)) => (card, Under::name(Some(resolve_obj(g, source)), 0)),
        None => (arg, None),
    };
    if cmd == "cast_grant" {
        let card = arg;
        let (card, face) = match card.split_once('.') {
            Some((c, "back")) => (c, CardFace::Back),
            Some((c, "front")) => (c, CardFace::Front),
            _ => (card, CardFace::Front),
        };
        return Action::CastGranted {
            card: resolve_obj(g, card),
            face: face.into(),
            under,
        };
    }
    if cmd == "act" {
        let (card, slot) = arg.split_once('.').unwrap_or((arg, "0"));
        let ability = match slot.strip_prefix('g') {
            Some(gained) => ActivatedAbilityIdentity::Gained {
                index: parse_u32(gained),
            },
            None => ActivatedAbilityIdentity::Printed {
                index: parse_u32(slot),
            },
        };
        return Action::ActivateAbility {
            object: resolve_obj(g, card),
            ability,
        };
    }
    let object = resolve_obj(g, arg);
    match cmd {
        "cast" => Action::Cast { card: object },
        "cast_back" => Action::CastBackFace { card: object },
        "cast_fused" => Action::CastFused { card: object },
        "cast_down" => Action::CastFaceDown {
            card: object,
            under,
        },
        "exile_hand" => Action::ExileFromHand { card: object },
        "land" => Action::PlayLand { object, under },
        "land_back" => Action::PlayLandBackFace { object, under },
        "mana" => Action::ActivateMana { object },
        "face_up" | "face_up_cost" => Action::TurnFaceUp {
            object,
            route: [FaceUpRoute::Morph, FaceUpRoute::ManaCost][usize::from(cmd == "face_up_cost")],
        },
        // CR 709.5e: `unlock_left`/`unlock_right` open that door.
        "unlock_left" | "unlock_right" => Action::UnlockDoor {
            permanent: object,
            half: [SplitHalf::Left, SplitHalf::Right][usize::from(cmd == "unlock_right")],
        },
        _ => panic!("unknown priority action {cmd}"),
    }
}

#[track_caller]
fn run_action_cmd(g: &mut Game, cmd: &str, rest: &str) -> bool {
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
        _ => return false,
    }
    true
}

fn hybrid_halves(rest: &str) -> Vec<HybridPayment> {
    (items(rest))
        .map(|tok| match tok {
            "life" | "P" => HybridPayment::PayTwoLife,
            "2" => HybridPayment::PayTwoGeneric,
            c => HybridPayment::Mana(parse_color(c)),
        })
        .collect()
}

#[track_caller]
fn run_payment_cmd(g: &mut Game, cmd: &str, rest: &str) -> bool {
    match cmd {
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
        "finish" | "finish_undo" | "cancel" | "back" => {
            let d = next_checked(g);
            let pay = PayAnswer::Finish {
                undo_on_failure: cmd == "finish_undo",
            };
            let ans = match cmd {
                "cancel" => Answer::Cancel,
                "back" => Answer::Back,
                _ => Answer::Pay { pay },
            };
            g.reply(&d, ans);
            g.complete_test_mana();
        }
        "hyb" => {
            let d = next_checked(g);
            let picks = vec![vec![crate::outcome_at(&d, hybrid_halves(rest))]];
            g.reply(&d, Answer::Pick { picks });
        }
        // CR 601.2b: the same symbols announced anew while the mana is paid.
        "announce" => {
            let d = next_checked(g);
            let halves = hybrid_halves(rest);
            let pay = PayAnswer::Announce { halves };
            g.reply(&d, Answer::Pay { pay });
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
        _ => return false,
    }
    true
}

#[track_caller]
fn run_choice_cmd(g: &mut Game, cmd: &str, rest: &str) -> bool {
    match cmd {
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
        // CR 201.4: answer "name a card".
        "name" => {
            let d = next_checked(g);
            let name = rest.trim().to_owned();
            g.reply(&d, Answer::Name { name });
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
        _ => return false,
    }
    true
}

#[track_caller]
fn run_step_cmd(g: &mut Game, raw: &str, cmd: &str, rest: &str) -> bool {
    match cmd {
        "pass" => {
            for _ in 0..rest.parse().unwrap_or(1) {
                let Some(d) = next_decision(Driver::settle(g, u64::MAX)) else {
                    return true;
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
                    return true;
                }
                let Some(d) = (match g.advance(Budget::new(1)) {
                    Advance::Suspended { .. } => continue,
                    boundary => next_decision(boundary),
                }) else {
                    return true;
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
                return true;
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
        _ => return false,
    }
    true
}

#[track_caller]
pub(super) fn run_cmd(g: &mut Game, raw: &str) {
    let (cmd, rest) = raw
        .split_once(' ')
        .map_or((raw, ""), |(c, r)| (c, r.trim()));
    if run_action_cmd(g, cmd, rest)
        || run_payment_cmd(g, cmd, rest)
        || run_choice_cmd(g, cmd, rest)
        || run_step_cmd(g, raw, cmd, rest)
    {
        return;
    }
    panic!("unknown script command {raw:?}");
}
