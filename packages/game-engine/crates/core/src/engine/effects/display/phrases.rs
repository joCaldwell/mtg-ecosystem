//! English phrase helpers, noun phrases, and protection quality text.
use crate::engine::PlayerId;
use mtg_contracts::kir::nouns::{self, Noun, Whose, capital};
use mtg_contracts::kir::{ControllerRole, DamageKindFilter, HistoryZone, PlayerExpr, Pred, Ref};
use mtg_contracts::{Keyword, KeywordAbility, Quantity};
use mtg_view::keyword_text;

pub(super) fn player_name(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "You".into()
    } else {
        format!("Seat {}", player.0 + 1)
    }
}

/// `player_name` where it doesn't start a sentence.
pub(super) fn player_inside(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "you".into()
    } else {
        player_name(viewer, player)
    }
}

/// "Seat 1 and you have hexproof": what a rule gives these players.
pub(super) fn players_text(viewer: PlayerId, players: &[PlayerId], does: &str) -> String {
    let names: Vec<String> = (players.iter())
        .map(|&p| player_inside(viewer, p))
        .collect();
    capital(&format!("{} {does}", list(&names)))
}

pub(super) fn player_list(viewer: PlayerId, players: &[PlayerId]) -> String {
    players
        .iter()
        .map(|&p| player_name(viewer, p))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn controls(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "you control".into()
    } else {
        format!("{} controls", player_name(viewer, player))
    }
}

pub(super) fn own(viewer: PlayerId, player: PlayerId) -> &'static str {
    if player == viewer { "your" } else { "their" }
}

pub(super) fn possessive(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "your".into()
    } else {
        format!("{}\u{2019}s", player_name(viewer, player))
    }
}

pub(super) fn signed(n: &Quantity) -> String {
    let s = n.to_string();
    if let Some(rest) = s.strip_prefix('-') {
        format!("\u{2212}{rest}")
    } else {
        format!("+{s}")
    }
}

pub(super) fn article(noun: &str) -> String {
    format!("{} {noun}", nouns::article(noun))
}

pub(super) fn list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

fn protection_hue(kw: KeywordAbility) -> Option<&'static str> {
    match kw {
        KeywordAbility::ProtectionFromWhite => Some("white"),
        KeywordAbility::ProtectionFromBlue => Some("blue"),
        KeywordAbility::ProtectionFromBlack => Some("black"),
        KeywordAbility::ProtectionFromRed => Some("red"),
        KeywordAbility::ProtectionFromGreen => Some("green"),
        _ => None,
    }
}

/// CR 702.16g-h: collapse multiple colour protections into one phrase.
pub(super) fn granted_keywords(kws: &[Keyword]) -> Vec<String> {
    let mut hues = Vec::new();
    for kw in kws {
        if let Some(h) = protection_hue(kw.name)
            && !hues.contains(&h)
        {
            hues.push(h);
        }
    }
    if hues.len() < 2 {
        return kws.iter().map(keyword_text).collect();
    }
    let first = kws.iter().position(|kw| protection_hue(kw.name).is_some());
    let one = if hues.len() == 5 {
        "protection from each color".to_owned()
    } else {
        let parts: Vec<String> = hues
            .iter()
            .enumerate()
            .map(|(i, h)| {
                if i > 0 {
                    format!("from {h}")
                } else {
                    (*h).into()
                }
            })
            .collect();
        format!("protection from {}", list(&parts))
    };
    kws.iter()
        .enumerate()
        .filter_map(|(i, kw)| {
            if Some(i) == first {
                Some(one.clone())
            } else if protection_hue(kw.name).is_some() {
                None
            } else {
                Some(keyword_text(kw))
            }
        })
        .collect()
}

fn is_you_role(role: ControllerRole) -> bool {
    matches!(
        role,
        ControllerRole::SpellController
            | ControllerRole::AbilityController
            | ControllerRole::StaticController
    )
}

pub(super) fn controller_of(player: &PlayerExpr, controller: PlayerId) -> Option<PlayerId> {
    match player {
        PlayerExpr::Is {
            who: Ref::Controller { role },
        } if is_you_role(*role) => Some(controller),
        _ => None,
    }
}

/// The things `is` describes, in the effect list's words.
pub(super) fn listed(
    is: &Pred,
    base: &'static str,
    viewer: PlayerId,
    controller: PlayerId,
) -> Option<String> {
    noun_seen(is, base, viewer, controller).map(Noun::plural)
}

/// The words for `is` in the effect list, where each player has a name.
pub(super) fn noun_seen(
    is: &Pred,
    base: &'static str,
    viewer: PlayerId,
    controller: PlayerId,
) -> Option<Noun> {
    nouns::noun(is, base, &|player| {
        if let PlayerExpr::OpponentsOf { player } = player {
            let who = controller_of(player, controller)?;
            return Some(Whose::many(format!(
                "{} opponents",
                possessive(viewer, who)
            )));
        }
        let who = controller_of(player, controller)?;
        Some(match who == viewer {
            true => Whose::you(),
            false => Whose::one(player_name(viewer, who)),
        })
    })
}

/// Format a list of protection qualities ("protection from Demons and from Dragons").
pub(super) fn protection_text(qualities: &[Pred]) -> String {
    let parts: Option<Vec<String>> = qualities
        .iter()
        .map(|q| nouns::quality(q).map(|p| format!("from {p}")))
        .collect();
    match parts {
        Some(parts) if !parts.is_empty() => format!("protection {}", list(&parts)),
        _ => "protection from a quality".into(),
    }
}

pub(super) fn damage_kind_prefix(kind: DamageKindFilter) -> &'static str {
    match kind {
        DamageKindFilter::Combat => "combat ",
        DamageKindFilter::Noncombat => "noncombat ",
        DamageKindFilter::All => "",
    }
}

pub(super) fn fallback(kind: &str, source: &str) -> String {
    format!("{kind} from {source}")
}

pub(super) fn cast_zone(from: Option<HistoryZone>, caster: PlayerId, viewer: PlayerId) -> String {
    match from {
        None | Some(HistoryZone::Any) => String::new(),
        Some(HistoryZone::OwnHand | HistoryZone::YourHand | HistoryZone::TheirHand) => {
            format!(" from {} hand", own(viewer, caster))
        }
        Some(HistoryZone::Hand) => " from a hand".into(),
        Some(HistoryZone::Graveyard) => " from a graveyard".into(),
        Some(HistoryZone::OwnGraveyard | HistoryZone::YourGraveyard) => {
            format!(" from {} graveyard", own(viewer, caster))
        }
        Some(HistoryZone::Exile) => " from exile".into(),
        Some(HistoryZone::Battlefield) => " from the battlefield".into(),
        Some(HistoryZone::Command) => " from the command zone".into(),
        Some(HistoryZone::Library) => " from a library".into(),
        Some(HistoryZone::OwnLibrary) => format!(" from {} library", own(viewer, caster)),
    }
}

/// CR 401.7: a card's place counted from the top of a library.
pub(in crate::engine) fn from_top(depth: u32) -> String {
    let ordinal = match depth {
        1 => return "on top".into(),
        2 => "second".into(),
        3 => "third".into(),
        4 => "fourth".into(),
        5 => "fifth".into(),
        6 => "sixth".into(),
        7 => "seventh".into(),
        _ => format!("number {depth}"),
    };
    format!("{ordinal} from the top")
}
