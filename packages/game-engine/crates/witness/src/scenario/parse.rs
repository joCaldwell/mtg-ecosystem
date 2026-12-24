//! Board, script, and expectation token parsing and card/target resolution.

use mtg_contracts::kir::CounterKind;
use mtg_contracts::{Color, KeywordAbility, Quantity};
use mtg_core::testkit::*;

pub(super) fn parts(spec: &str) -> impl Iterator<Item = &str> {
    spec.split(';').map(str::trim).filter(|s| !s.is_empty())
}

pub(super) fn items(list: &str) -> impl Iterator<Item = &str> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// Expected list with a dash for no values.
pub(super) fn values(s: &str) -> impl Iterator<Item = &str> {
    items(if s == "-" { "" } else { s })
}

pub(super) fn split_eq(s: &str) -> (&str, &str) {
    s.split_once('=')
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or_else(|| panic!("expected key=value, got {s:?}"))
}

pub(super) fn split_count(s: &str) -> (&str, usize) {
    if let Some((name, n)) = s.rsplit_once('*')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return (name.trim(), n.parse().unwrap());
    }
    (s.trim(), 1)
}

pub(super) fn parse_u8(s: &str) -> u8 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid u8 {s:?}"))
}

pub(super) fn parse_u32(s: &str) -> u32 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid u32 {s:?}"))
}

pub(super) fn parse_i64(s: &str) -> i64 {
    s.trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid i64 {s:?}"))
}

pub(super) fn parse_bool(s: &str) -> bool {
    match s.trim() {
        "y" | "yes" | "true" | "1" => true,
        "n" | "no" | "false" | "0" => false,
        _ => panic!("invalid bool {s:?}"),
    }
}

pub(super) fn parse_color(s: &str) -> Color {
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

pub(super) fn parse_step(s: &str) -> TurnStep {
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

pub(super) fn parse_placement_head(head: &str) -> (u8, u8, Zone, bool) {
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

pub(super) fn parse_zone(s: &str) -> Zone {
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

pub(super) fn parse_keyword(s: &str) -> KeywordAbility {
    let normalized = s.trim().to_ascii_lowercase().replace('-', " ");
    serde_json::from_value(serde_json::Value::String(normalized.clone()))
        .unwrap_or_else(|_| panic!("unknown keyword {s:?} (normalized {normalized:?})"))
}

pub(super) fn parse_counter(s: &str) -> CounterKind {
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

pub(super) fn resolve_card(g: &Game, tok: &str) -> CardId {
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

pub(super) fn resolve_obj(g: &Game, tok: &str) -> ObjectId {
    g.obj(resolve_card(g, tok).0)
}

pub(super) fn parse_mana_cost(s: &str) -> ManaCost {
    let s = s.trim();
    let (gen_s, col_s) = match s.split_once('+') {
        Some((g, c)) => (g.trim(), Some(c.trim())),
        None => (s, None),
    };
    let generic = Quantity::from(parse_i64(gen_s));
    let mut cost = ManaCost::new(generic, vec![]);
    let symbols = col_s.filter(|c| *c != "-").unwrap_or_default().split(',');
    for symbol in symbols.map(str::trim).filter(|t| !t.is_empty()) {
        match symbol {
            "S" => cost.add_part(mtg_contracts::ManaPart::snow()),
            color => cost.colored.push(parse_color(color)),
        }
    }
    cost
}

pub(super) fn parse_targets(g: &Game, s: &str) -> Vec<TargetEntity> {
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

pub(super) fn parse_target_candidates(g: &Game, s: &str) -> Vec<Candidate<Rules>> {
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

pub(super) fn parse_u32_list(s: &str) -> Vec<u32> {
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

pub(super) fn resolve_card_list(g: &Game, s: &str) -> Vec<u32> {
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
