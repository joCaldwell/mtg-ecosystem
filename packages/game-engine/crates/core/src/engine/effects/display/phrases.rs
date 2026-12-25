//! English phrase helpers, noun phrases, and protection quality text.
use crate::engine::PlayerId;
use mtg_contracts::kir::{
    Amount, Atom, Cmp, ControllerRole, DamageKindFilter, HistoryZone, PlayerExpr, Pred, Ref,
};
use mtg_contracts::{CardKind, Color, Keyword, KeywordAbility, Quantity};
use mtg_view::{keyword_name, keyword_text};
use std::collections::BTreeSet;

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
    // As it is said: "an 8/8", "an 11/11", "an 18/18", "a Unicorn".
    let number = noun.split(|c: char| !c.is_ascii_digit()).next();
    let vowel = matches!(number, Some("11" | "18"))
        || noun.starts_with(['8', 'a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U'])
            && !noun.starts_with("Uni");
    format!("{} {noun}", if vowel { "an" } else { "a" })
}

pub(super) fn alternatives(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} or {}", items[0], items[1]),
        n => format!("{}, or {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

pub(super) fn list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

pub(in crate::engine) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub(super) fn plural_kind(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Land => "lands",
        CardKind::Creature => "creatures",
        CardKind::Instant => "instants",
        CardKind::Sorcery => "sorceries",
        CardKind::Enchantment => "enchantments",
        CardKind::Artifact => "artifacts",
        CardKind::Planeswalker => "planeswalkers",
        CardKind::Kindred => "kindreds",
    }
}

pub(super) fn kind_word(kind: CardKind) -> &'static str {
    mtg_view::card_kind_str(kind)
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

fn cardinality(groups: &[Pred]) -> Option<&'static str> {
    let colors = [Color::W, Color::U, Color::B, Color::R, Color::G];
    let mut expected = BTreeSet::<String>::new();
    if groups.len() == 5 {
        for c in colors {
            expected.insert(mtg_view::color_code(c).to_owned());
        }
    } else if groups.len() == 10 {
        for i in 0..colors.len() {
            for j in (i + 1)..colors.len() {
                expected.insert(format!(
                    "{}{}",
                    mtg_view::color_code(colors[i]),
                    mtg_view::color_code(colors[j])
                ));
            }
        }
    } else {
        return None;
    }
    for group in groups {
        let yes: Vec<Color> = group
            .0
            .iter()
            .filter_map(|a| match a {
                Atom::Color { color } => Some(*color),
                _ => None,
            })
            .collect();
        let no: Vec<Color> = group
            .0
            .iter()
            .filter_map(|a| match a {
                a => match a.denied() {
                    Some(Atom::Color { color }) => Some(*color),
                    _ => None,
                },
            })
            .collect();
        if groups.len() == 5 {
            if group.0.len() != 5
                || yes.len() != 1
                || !colors.iter().all(|c| *c == yes[0] || no.contains(c))
            {
                return None;
            }
        } else if group.0.len() != 2 || yes.len() != 2 {
            return None;
        }
        let key: String = yes.iter().map(|&c| mtg_view::color_code(c)).collect();
        if !expected.remove(&key) {
            return None;
        }
    }
    if !expected.is_empty() {
        return None;
    }
    Some(if groups.len() == 5 {
        "monocolored"
    } else {
        "multicolored"
    })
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine) enum NounBase {
    Sources,
    Creatures,
    Permanents,
    Spells,
    Spell,
    Cards,
    Quality,
}

impl NounBase {
    fn word(self) -> &'static str {
        match self {
            Self::Sources => "sources",
            Self::Creatures => "creatures",
            Self::Permanents => "permanents",
            Self::Spells => "spells",
            Self::Spell => "spell",
            Self::Cards => "cards",
            Self::Quality => "quality",
        }
    }
}

pub(in crate::engine) fn noun_phrase(
    pred: &Pred,
    base: NounBase,
    viewer: Option<PlayerId>,
    controller: PlayerId,
) -> Option<String> {
    // CR 903.3: a commander is one card, so no plural follows it.
    if let ([Atom::CommanderOf { player }], NounBase::Spells) = (pred.0.as_slice(), base) {
        let who = controller_of(player, controller)?;
        return Some(format!("{} commander", possessive(viewer?, who)));
    }
    let mut before: Vec<String> = Vec::new();
    let mut subtypes: Vec<String> = Vec::new();
    let mut after: Vec<String> = Vec::new();
    let mut kinds: Vec<CardKind> = Vec::new();
    let mut either: Option<Vec<CardKind>> = None;
    let mut token = false;

    for atom in &pred.0 {
        if base == NounBase::Quality
            && !matches!(
                atom.stripped(),
                Atom::Type { .. }
                    | Atom::Subtype { .. }
                    | Atom::Supertype { .. }
                    | Atom::AnyOf { .. }
            )
        {
            return None;
        }
        match atom {
            Atom::Type { kind } => kinds.push(*kind),
            Atom::AnyType { kinds: ks } => {
                if either.is_some() || ks.is_empty() {
                    return None;
                }
                either = Some(ks.clone());
            }
            Atom::AnyOf { alternatives: alts } => {
                if let Some(count) = cardinality(alts) {
                    before.push(count.into());
                } else {
                    if base == NounBase::Quality || either.is_some() || alts.is_empty() {
                        return None;
                    }
                    let mut ks = Vec::with_capacity(alts.len());
                    for alt in alts {
                        if let [Atom::Type { kind }] = alt.0.as_slice() {
                            ks.push(*kind);
                        } else {
                            return None;
                        }
                    }
                    either = Some(ks);
                }
            }
            Atom::Subtype { subtype } => subtypes.push(subtype.clone()),
            Atom::Supertype { supertype } => before.push(supertype.word().into()),
            Atom::Tapped => before.push("tapped".into()),
            Atom::Untapped => before.push("untapped".into()),
            Atom::FaceUp => before.push("face-up".into()),
            Atom::FaceDown => before.push("face-down".into()),
            Atom::Attacking { .. } => before.push("attacking".into()),
            Atom::Blocking { attacker: None } => before.push("blocking".into()),
            Atom::Blocked { by: None } => before.push("blocked".into()),
            Atom::Equipped => before.push("equipped".into()),
            Atom::Enchanted => before.push("enchanted".into()),
            Atom::BackFaceUp => before.push("transformed".into()),
            Atom::Modified => before.push("modified".into()),
            Atom::Color { color } => before.push(color.word().into()),
            Atom::Token => token = true,
            Atom::Keyword { keyword } => after.push(format!("with {}", keyword_name(*keyword))),
            Atom::Not { is } => match is.0.as_slice() {
                [Atom::Type { kind }] => before.push(format!("non{}", kind_word(*kind))),
                [Atom::Subtype { subtype }] => before.push(format!("non-{subtype}")),
                [Atom::Supertype { supertype }] => {
                    before.push(format!("non{}", supertype.word()));
                }
                [Atom::Color { color }] if *color != Color::C => {
                    before.push(format!("non{}", color.word()));
                }
                [Atom::Token] => before.push("nontoken".into()),
                [Atom::Keyword { keyword }] => {
                    after.push(format!("without {}", keyword_name(*keyword)));
                }
                _ => return None,
            },
            Atom::Named { name } => after.push(format!("named {name}")),
            Atom::ManaCostX {} => after.push("with {X} in their mana costs".into()),
            Atom::ManaValue {
                cmp,
                value: Amount::Fixed { value },
            } => after.push(match cmp {
                Cmp::AtLeast => format!("with mana value {value} or greater"),
                Cmp::AtMost => format!("with mana value {value} or less"),
                Cmp::Exactly => format!("with mana value {value}"),
            }),
            Atom::OwnedBy { player } if viewer == Some(controller) => after.push(
                match player.is_you() {
                    true => "you own",
                    false => "you don\u{2019}t own",
                }
                .into(),
            ),
            Atom::ControlledBy { player } => {
                let viewer = viewer?;
                match player {
                    PlayerExpr::OpponentsOf { player: of } => {
                        let who = controller_of(of, controller)?;
                        let prefix = if who == viewer {
                            "your".into()
                        } else {
                            format!("{}\u{2019}s", player_name(viewer, who))
                        };
                        after.push(format!("{prefix} opponents control"));
                    }
                    other => {
                        let who = controller_of(other, controller)?;
                        after.push(controls(viewer, who));
                    }
                }
            }
            _ => return None,
        }
    }

    if either.is_some() && !kinds.is_empty() {
        return None;
    }

    assemble_noun(
        base,
        before,
        subtypes,
        after,
        &kinds,
        either.as_deref(),
        token,
    )
}

fn assemble_noun(
    base: NounBase,
    before: Vec<String>,
    mut subtypes: Vec<String>,
    after: Vec<String>,
    kinds: &[CardKind],
    either: Option<&[CardKind]>,
    token: bool,
) -> Option<String> {
    let mut head: Vec<String> = subtypes.clone();
    if let Some(ks) = either {
        let names: Vec<String> = ks.iter().map(|&k| kind_word(k).into()).collect();
        head.push(alternatives(&names));
    }
    head.extend(kinds.iter().map(|&k| kind_word(k).into()));

    if base == NounBase::Quality && kinds.is_empty() {
        let mut parts = before;
        let last = subtypes.pop();
        parts.extend(subtypes);
        if let Some(n) = last {
            parts.push(mtg_contracts::kir::subtype_plural(&n).unwrap_or(n));
        }
        let joined = parts.join(" ");
        return (!joined.is_empty()).then_some(joined);
    }

    let noun = if token {
        let mut h = head;
        h.push("tokens".into());
        h.join(" ")
    } else if matches!(
        base,
        NounBase::Sources | NounBase::Creatures | NounBase::Permanents | NounBase::Quality
    ) && !kinds.is_empty()
        && either.is_none()
    {
        let mut parts = subtypes;
        parts.extend(
            kinds[..kinds.len() - 1]
                .iter()
                .map(|&k| kind_word(k).into()),
        );
        parts.push(plural_kind(*kinds.last().unwrap()).into());
        parts.join(" ")
    } else if matches!(base, NounBase::Sources | NounBase::Permanents)
        && let Some(ks) = either
        && kinds.is_empty()
        && subtypes.is_empty()
    {
        let names: Vec<String> = ks.iter().map(|&k| plural_kind(k).into()).collect();
        alternatives(&names)
    } else {
        let mut h = head;
        h.push(base.word().into());
        h.join(" ")
    };

    let mut out = before;
    out.push(noun);
    out.extend(after);
    Some(out.join(" "))
}

/// Format one protection quality predicate as a display phrase ("Demons",
/// "monocolored creatures", or fallback `None`).
pub(in crate::engine) fn quality_phrase(quality: &Pred) -> Option<String> {
    noun_phrase(quality, NounBase::Quality, None, PlayerId(0))
}

/// Format a list of protection qualities ("protection from Demons and from Dragons").
pub(super) fn protection_text(qualities: &[Pred]) -> String {
    let parts: Option<Vec<String>> = qualities
        .iter()
        .map(|q| quality_phrase(q).map(|p| format!("from {p}")))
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
        Some(HistoryZone::OwnHand | HistoryZone::YourHand) => {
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
