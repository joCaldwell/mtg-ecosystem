//! Rust-owned display formatting for effects, protection qualities and
//! restricted mana buckets (replaces TS IR interpretation in `live-effects.ts`
//! and `live-mana.ts` with byte-identical output).
use super::*;
use mtg_contracts::kir::{
    ActivationBan, Amount, Atom, ChangeOp, Cmp, CombatAct, CombatObstacle, CombatOther, CombatRule,
    CombatSays, CombatScope, Cond, ControllerRole, DamageAssignment, DamageKindFilter, Destination,
    EventChange, EventObjectRole, EventPattern, HandSizeChange, HistoryZone, LibraryPlace,
    NamedTurn, Node, PermitHolder, PlayAction, PlayedFrom, PlayerAction, PlayerExpr, Pred, Ref,
    ReplacedEvent, ReplacementUses, Scope, SetExpr, SpendAs, SubtypeFamily, TokenChange, Verb,
    Waits, ZoneExpr,
};
use mtg_contracts::{ManaPurchase, ManaSpendEffect, mana_spend::CostMark};
use mtg_view::{
    EffectMark, EffectMarkIcon, EffectMarkTone, VisibleEffect, VisibleEffectKind,
    VisibleEffectSource, VisibleMana, VisibleManaRule, VisiblePlayerRule, VisibleTarget,
    VisibleUnmet, beginning_step_label, counter_kind_label, keyword_name, keyword_text,
};
use std::collections::BTreeSet;

mod becomes;
mod combat;
use becomes::changes_text;
use combat::{combat_mark, combat_rules_text};

fn player_name(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "You".into()
    } else {
        format!("Seat {}", player.0 + 1)
    }
}

/// `player_name` where it doesn't start a sentence.
fn player_inside(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "you".into()
    } else {
        player_name(viewer, player)
    }
}

/// "Seat 1 and you have hexproof": what a rule gives these players.
fn players_text(viewer: PlayerId, players: &[PlayerId], does: &str) -> String {
    let names: Vec<String> = (players.iter())
        .map(|&p| player_inside(viewer, p))
        .collect();
    capital(&format!("{} {does}", list(&names)))
}

fn player_list(viewer: PlayerId, players: &[PlayerId]) -> String {
    players
        .iter()
        .map(|&p| player_name(viewer, p))
        .collect::<Vec<_>>()
        .join(", ")
}

fn controls(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "you control".into()
    } else {
        format!("{} controls", player_name(viewer, player))
    }
}

fn own(viewer: PlayerId, player: PlayerId) -> &'static str {
    if player == viewer { "your" } else { "their" }
}

fn possessive(viewer: PlayerId, player: PlayerId) -> String {
    if player == viewer {
        "your".into()
    } else {
        format!("{}\u{2019}s", player_name(viewer, player))
    }
}

fn signed(n: &Quantity) -> String {
    let s = n.to_string();
    if let Some(rest) = s.strip_prefix('-') {
        format!("\u{2212}{rest}")
    } else {
        format!("+{s}")
    }
}

fn article(noun: &str) -> String {
    // As it is said: "an 8/8", "an 11/11", "an 18/18", "a Unicorn".
    let number = noun.split(|c: char| !c.is_ascii_digit()).next();
    let vowel = matches!(number, Some("11" | "18"))
        || noun.starts_with(['8', 'a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U'])
            && !noun.starts_with("Uni");
    format!("{} {noun}", if vowel { "an" } else { "a" })
}

fn alternatives(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} or {}", items[0], items[1]),
        n => format!("{}, or {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

fn list(items: &[String]) -> String {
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

fn plural_kind(kind: CardKind) -> &'static str {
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

fn kind_word(kind: CardKind) -> &'static str {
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
fn granted_keywords(kws: &[Keyword]) -> Vec<String> {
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
                Atom::NotColor { color } => Some(*color),
                _ => None,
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

fn controller_of(player: &PlayerExpr, controller: PlayerId) -> Option<PlayerId> {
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
                atom,
                Atom::Type { .. }
                    | Atom::Subtype { .. }
                    | Atom::NotSubtype { .. }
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
            Atom::NotType { kind } => before.push(format!("non{}", kind_word(*kind))),
            Atom::Subtype { subtype } => subtypes.push(subtype.clone()),
            Atom::NotSubtype { subtype } => before.push(format!("non-{subtype}")),
            Atom::Supertype { supertype } => before.push(supertype.word().into()),
            Atom::NotSupertype { supertype } => before.push(format!("non{}", supertype.word())),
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
            Atom::NotColor { color } => {
                if *color == Color::C {
                    return None;
                }
                before.push(format!("non{}", color.word()));
            }
            Atom::Token => token = true,
            Atom::NotToken => before.push("nontoken".into()),
            Atom::Keyword { keyword } => after.push(format!("with {}", keyword_name(*keyword))),
            Atom::NotKeyword { keyword } => {
                after.push(format!("without {}", keyword_name(*keyword)))
            }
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

    let mut head: Vec<String> = subtypes.clone();
    if let Some(ks) = &either {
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
        && let Some(ks) = &either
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
pub(in crate::engine) fn protection_text(qualities: &[Pred]) -> String {
    let parts: Option<Vec<String>> = qualities
        .iter()
        .map(|q| quality_phrase(q).map(|p| format!("from {p}")))
        .collect();
    match parts {
        Some(parts) if !parts.is_empty() => format!("protection {}", list(&parts)),
        _ => "protection from a quality".into(),
    }
}

/// The [`VisibleMana::key`] of mana of this kind: its color, then whatever
/// sets it apart.
pub(in crate::engine) fn mana_key(kind: &ManaKind) -> String {
    let mut key = VisibleMana::plain_key(kind.color);
    for mark in kind.from.iter() {
        key.push_str(&format!(".{mark:?}"));
    }
    if !kind.until.is_step() {
        key.push_str(&format!("~{:?}", kind.until));
    }
    if let Some(rule) = &kind.rule {
        key.push('#');
        key.push_str(&rule_key(rule));
    }
    key
}

fn rule_key(rule: &ManaUnitRule) -> String {
    mtg_contracts::digest(rule).unwrap_or_default()
}

/// One entry of `owner`'s pool as `viewer` sees it.
pub(in crate::engine) fn format_mana(
    unit: &ManaUnit,
    viewer: PlayerId,
    owner: PlayerId,
) -> VisibleMana {
    let kind = &unit.kind;
    VisibleMana {
        key: mana_key(kind),
        color: kind.color,
        amount: unit.amount.clone(),
        marks: kind.from.iter().collect(),
        rule: (kind.rule.as_deref()).map(|rule| format_mana_rule(rule, viewer, owner)),
        until: kind.until,
        emptying: false,
    }
}

/// "cast [spells]", "activate abilities of [sources]" and the like.
fn purchase_text(purchase: &ManaPurchase, viewer: PlayerId, owner: PlayerId) -> String {
    match purchase {
        ManaPurchase::Spell {
            filter,
            from,
            has,
            paid,
        } => {
            let mut noun = noun_phrase(filter, NounBase::Spells, Some(viewer), owner)
                .unwrap_or_else(|| "certain spells".into());
            if let Some(keyword) = paid {
                noun = format!("{noun} paying {}", keyword.label(false).to_lowercase());
            }
            if let Some(keyword) = has {
                noun = format!("{noun} with {}", keyword.label(false).to_lowercase());
            }
            format!("cast {noun}{}", cast_zone(*from, owner, viewer))
        }
        ManaPurchase::Activation {
            source, keyword, ..
        } => {
            let what = match keyword {
                Some(keyword) => format!("{} abilities", keyword.name()),
                None => "abilities".into(),
            };
            if source.is_empty() {
                return format!("activate {what}");
            }
            let of = noun_phrase(source, NounBase::Sources, Some(viewer), owner)
                .unwrap_or_else(|| "certain sources".into());
            format!("activate {what} of {of}")
        }
        ManaPurchase::TurnFaceUp { permanent } => {
            let what = noun_phrase(permanent, NounBase::Permanents, Some(viewer), owner)
                .unwrap_or_else(|| "certain permanents".into());
            format!("turn {what} face up")
        }
        ManaPurchase::Foretell {} => "foretell a card".into(),
        ManaPurchase::UnlockDoor {} => "unlock a door".into(),
        ManaPurchase::CostContains { symbol } => match symbol {
            CostMark::X => "pay costs that contain {X}".into(),
            CostMark::Colorless => "pay costs that contain {C}".into(),
        },
    }
}

/// What a rule on mana that `viewer` could add says.
pub(in crate::engine) fn mana_rule_label(rule: &ManaUnitRule, viewer: PlayerId) -> String {
    format_mana_rule(rule, viewer, viewer).label
}

/// What a rule on mana says, for a chip of the pool and for a spend control.
fn format_mana_rule(rule: &ManaUnitRule, viewer: PlayerId, owner: PlayerId) -> VisibleManaRule {
    let list = |purchases: &[ManaPurchase]| {
        let uses: Vec<_> = (purchases.iter())
            .map(|purchase| purchase_text(purchase, viewer, owner))
            .collect();
        uses.join(" or ")
    };
    let mut clauses = Vec::new();
    if !rule.permit.is_empty() {
        clauses.push(format!("Spend only to {}", list(&rule.permit)));
    }
    if !rule.forbid.is_empty() {
        clauses.push(format!("Can't be spent to {}", list(&rule.forbid)));
    }
    if let Some(spent) = &rule.on_spend {
        match spent {
            ManaSpendEffect::CannotBeCountered { .. } => {
                clauses.push("that spell can't be countered".into());
            }
            ManaSpendEffect::Trigger { .. } => {
                clauses.push("spending it triggers an ability".into());
            }
            ManaSpendEffect::EntryCounters { spell, .. } => {
                let noun = noun_phrase(spell, NounBase::Spells, Some(viewer), owner)
                    .unwrap_or_else(|| "certain spells".into());
                clauses.push(format!(
                    "spent on {noun}, its permanent enters with additional counters"
                ));
            }
        }
    }
    let label = clauses.join("; ");

    let short = |purchases: &[ManaPurchase]| {
        let mut uses = Vec::new();
        for purchase in purchases {
            let s = match purchase {
                ManaPurchase::Spell { .. } => "spells",
                ManaPurchase::Activation { .. } => "abilities",
                ManaPurchase::TurnFaceUp { .. } => "turning face up",
                ManaPurchase::Foretell {} => "foretelling",
                ManaPurchase::UnlockDoor {} => "unlocking",
                ManaPurchase::CostContains { symbol } => match symbol {
                    CostMark::X => "costs that contain {X}",
                    CostMark::Colorless => "costs that contain {C}",
                },
            };
            if !uses.contains(&s) {
                uses.push(s);
            }
        }
        uses.join(" or ")
    };
    let short_label = match (rule.permit.is_empty(), rule.forbid.is_empty()) {
        (false, _) => format!("for {}", short(&rule.permit)),
        (true, false) => format!("not for some {}", short(&rule.forbid)),
        (true, true) => "for anything".into(),
    };

    VisibleManaRule {
        key: rule_key(rule),
        label,
        short_label,
    }
}

fn damage_kind_prefix(kind: DamageKindFilter) -> &'static str {
    match kind {
        DamageKindFilter::Combat => "combat ",
        DamageKindFilter::Noncombat => "noncombat ",
        DamageKindFilter::All => "",
    }
}

fn fallback(kind: &str, source: &str) -> String {
    format!("{kind} from {source}")
}

fn cast_zone(from: Option<HistoryZone>, caster: PlayerId, viewer: PlayerId) -> String {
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

fn move_event(from: Option<&ZoneExpr>, to: Option<&ZoneExpr>) -> Option<&'static str> {
    let anywhere = ZoneExpr::Anywhere;
    let (from, to) = (from.unwrap_or(&anywhere), to.unwrap_or(&anywhere));
    let graveyard = matches!(
        to,
        ZoneExpr::Graveyards
            | ZoneExpr::Graveyard {
                of: PlayerExpr::OwnerOf { .. }
            }
    );
    if matches!(from, ZoneExpr::Battlefield) && graveyard {
        return Some("die");
    }
    if matches!(from, ZoneExpr::Battlefield) && matches!(to, ZoneExpr::Anywhere) {
        return Some("leave the battlefield");
    }
    if matches!((from, to), (ZoneExpr::Anywhere, ZoneExpr::Battlefield)) {
        return Some("enter without being cast");
    }
    if matches!(from, ZoneExpr::Anywhere) && graveyard {
        return Some("be put into a graveyard");
    }
    None
}

/// What an amount becomes: "×2", "+1".
fn changed_amount(change: &QuantityModification) -> String {
    match change {
        QuantityModification::Add { amount } => format!("+{amount}"),
        QuantityModification::Subtract { amount } => format!("\u{2212}{amount}"),
        QuantityModification::Multiply { factor } => format!("\u{d7}{factor}"),
        QuantityModification::Half { .. } => "halved".into(),
    }
}

/// What replaces a counted event: "Tokens created ×2", "The next card draw
/// is replaced".
fn counted_event(
    event: &ReplacedEvent,
    change: &EventChange,
    uses: &ReplacementUses,
) -> Option<String> {
    let (counted, once) = match event {
        ReplacedEvent::DrawCard { .. } => ("Cards drawn", "card draw"),
        ReplacedEvent::GainLife { .. } => ("Life gained", "life gain"),
        ReplacedEvent::LoseLife { .. } => ("Life lost", "life loss"),
        ReplacedEvent::Mill { .. } => ("Cards milled", "mill"),
        ReplacedEvent::PutCounters { .. } => ("Counters put", "counter placement"),
        ReplacedEvent::CreateTokens { .. } => ("Tokens created", "token creation"),
        _ => return None,
    };
    Some(match change {
        EventChange::Amount { change } => format!("{counted} {}", changed_amount(change)),
        EventChange::Tokens {
            change: TokenChange::Multiply { factor },
        } => format!("{counted} \u{d7}{factor}"),
        EventChange::Nothing if *uses == ReplacementUses::Next => {
            format!("The next {once} is replaced")
        }
        EventChange::Nothing => format!("Each {once} is replaced"),
        _ => return None,
    })
}

/// The players an installed replacement of `controller`'s means by `who`.
pub(in crate::engine) fn affected_players(
    txn: &RulesTxn,
    controller: PlayerId,
    bound: &replacement::Bindings,
    who: &PlayerExpr,
) -> Vec<PlayerId> {
    let reader = replacement::Reader::Installed {
        you: controller,
        bound,
    };
    let mut players = txn.live_players();
    players.retain(|player| reader.player_in(txn, who, *player));
    players.sort_unstable();
    players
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

fn destination_text(to: &Destination, source: &str) -> Option<String> {
    Some(match to {
        Destination::Exile { .. } | Destination::ExileLinkedToSource { .. } => "exile it".into(),
        Destination::ExileUntilSourceLeaves => {
            format!("exile it until {source} leaves the battlefield")
        }
        Destination::OwnerHand => "return it to its owner\u{2019}s hand".into(),
        Destination::Library { at, .. } => match at {
            LibraryPlace::Top => "put it on top of its owner\u{2019}s library".into(),
            LibraryPlace::Bottom => "put it on the bottom of its owner\u{2019}s library".into(),
            LibraryPlace::Nth { depth } => format!(
                "put it into its owner\u{2019}s library {}",
                from_top(*depth)
            ),
            LibraryPlace::Shuffled { .. } => "shuffle it into its owner\u{2019}s library".into(),
        },
        Destination::Command => "put it into the command zone".into(),
        Destination::OwnerGraveyard => "put it into its owner\u{2019}s graveyard".into(),
        _ => return None,
    })
}

/// " from graveyards or libraries".
fn played_from_text(from: &PlayedFrom) -> String {
    let zones: Vec<_> = (from.zones.iter())
        .map(|zone| match zone {
            HistoryZone::Hand => "hands",
            HistoryZone::OwnHand => "their hand",
            HistoryZone::Graveyard => "graveyards",
            HistoryZone::OwnGraveyard => "their graveyard",
            HistoryZone::Library => "libraries",
            HistoryZone::Exile => "exile",
            HistoryZone::Command => "the command zone",
            _ => "anywhere",
        })
        .collect();
    let except = if from.elsewhere {
        "anywhere other than "
    } else {
        ""
    };
    format!(" from {except}{}", zones.join(" or "))
}

fn player_action_text(
    action: &PlayerAction,
    viewer: PlayerId,
    controller: PlayerId,
) -> Option<String> {
    match action {
        PlayerAction::PlayLand { from } => {
            let from = from.as_ref().map(played_from_text);
            Some(format!(
                "can\u{2019}t play lands{}",
                from.unwrap_or_default()
            ))
        }
        PlayerAction::Cast {
            spells,
            from,
            after,
        } => {
            let mut noun = noun_phrase(spells, NounBase::Spells, Some(viewer), controller)?;
            noun.extend(from.as_ref().map(played_from_text));
            Some(match after {
                0 => format!("can\u{2019}t cast {noun}"),
                1 => {
                    let noun = noun.replacen("spells", "spell", 1);
                    format!("can\u{2019}t cast more than one {noun} each turn")
                }
                n => format!("can\u{2019}t cast more than {n} {noun} each turn"),
            })
        }
        PlayerAction::Activate { abilities, sources } => {
            let except = match abilities {
                ActivationBan::NonMana => " that aren\u{2019}t mana abilities",
                ActivationBan::All => "",
            };
            match sources {
                None => Some(format!("can\u{2019}t activate abilities{except}")),
                Some(filter) => {
                    let noun = noun_phrase(filter, NounBase::Sources, Some(viewer), controller)?;
                    Some(format!("can\u{2019}t activate abilities of {noun}{except}"))
                }
            }
        }
        PlayerAction::GainLife => Some("can\u{2019}t gain life".into()),
        PlayerAction::LoseLife => Some("can\u{2019}t lose life".into()),
        PlayerAction::LoseGame => Some("can\u{2019}t lose the game".into()),
        PlayerAction::WinGame => Some("can\u{2019}t win the game".into()),
    }
}

/// What else a prevention does, as sentences after its own.
fn prevention_followup(
    after: Option<&Node>,
    source: &str,
    viewer: PlayerId,
    controller: PlayerId,
) -> String {
    let Some(body) = after else {
        return String::new();
    };
    let steps: &[Node] = match body {
        Node::Seq(seq) => seq.as_slice(),
        single => std::slice::from_ref(single),
    };
    let more = || format!(". Then it does what {source} says");
    let mut phrases = Vec::new();
    for step in steps {
        let Node::Do(verb) = step else {
            return more();
        };
        match verb {
            Verb::GainLife { player, amount }
                if matches!(
                    player,
                    PlayerExpr::Is {
                        who: Ref::Controller { .. }
                    }
                ) && matches!(
                    amount,
                    mtg_contracts::kir::Amount::Var {
                        of: Ref::EventAmount
                    }
                ) =>
            {
                let verb = if controller == viewer {
                    "gain"
                } else {
                    "gains"
                };
                phrases.push(format!(
                    "{} {verb} that much life",
                    player_name(viewer, controller)
                ));
            }
            Verb::PutCounters { parts } if parts.len() == 1 => {
                let p = &parts[0];
                if !matches!(
                    p.on,
                    SetExpr::One {
                        object: Ref::EventObject {
                            role: EventObjectRole::Damaged
                        }
                    }
                ) || !matches!(
                    p.amount,
                    mtg_contracts::kir::Amount::Var {
                        of: Ref::EventAmount
                    }
                ) {
                    return more();
                }
                phrases.push(format!(
                    "Put that many {} counters on it",
                    counter_kind_label(&p.counter)
                ));
            }
            _ => return more(),
        }
    }
    format!(". {}", phrases.join(". "))
}

fn ref_name(r: &Ref, source: &str, recipient: Option<&str>) -> Option<String> {
    match r {
        Ref::Source => Some(source.to_owned()),
        Ref::Target { slot: 0, .. } | Ref::Recipient => recipient.map(str::to_owned),
        _ => None,
    }
}

pub(in crate::engine) fn format_condition(
    cond: &Cond,
    viewer: PlayerId,
    controller: PlayerId,
    source: &str,
    recipient: Option<&str>,
) -> Option<String> {
    match cond {
        Cond::Exists { set } => {
            if let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
                && let [Atom::Is { object }] = filter.0.as_slice()
            {
                let obj = ref_name(object, source, recipient)?;
                return Some(format!("{obj} is on the battlefield"));
            }
            None
        }
        Cond::Compare {
            left:
                Amount::CountersOn {
                    object,
                    counter: Some(kind),
                },
            cmp: Cmp::AtLeast,
            right: Amount::Fixed { value },
        } if *value == Quantity::from(1) => {
            let obj = ref_name(object, source, recipient)?;
            let counter = format!("{} counter", counter_kind_label(kind));
            Some(format!("{obj} has {} on it", article(&counter)))
        }
        Cond::Satisfies { object, filter } => {
            let obj = ref_name(object, source, recipient)?;
            if filter.0.is_empty() {
                return None;
            }
            let mut states = Vec::new();
            for atom in &filter.0 {
                match atom {
                    Atom::Tapped => states.push("tapped"),
                    Atom::Untapped => states.push("untapped"),
                    Atom::FaceUp => states.push("face-up"),
                    Atom::FaceDown => states.push("face-down"),
                    Atom::Attacking { .. } => states.push("attacking"),
                    Atom::Blocking { attacker: None } => states.push("blocking"),
                    Atom::ControlledBy { player } if filter.0.len() == 1 => {
                        let who = controller_of(player, controller)?;
                        return Some(format!("{} {obj}", controls(viewer, who)));
                    }
                    Atom::Equipped => states.push("equipped"),
                    Atom::Enchanted => states.push("enchanted"),
                    _ => return None,
                }
            }
            Some(format!("{obj} is {}", states.join(" and ")))
        }
        Cond::All { conditions } => {
            if conditions.is_empty() {
                return None;
            }
            let parts: Option<Vec<String>> = conditions
                .iter()
                .map(|c| format_condition(c, viewer, controller, source, recipient))
                .collect();
            Some(parts?.join(" and "))
        }
        Cond::ChoseWord { word, .. } => Some(format!("{word} was chosen")),
        Cond::DayNight { is } => Some(match is {
            mtg_contracts::kir::DayNight::Day => "it\u{2019}s day".into(),
            mtg_contracts::kir::DayNight::Night => "it\u{2019}s night".into(),
        }),
        _ => None,
    }
}

fn delayed_event_text(
    (event, waits): (&EventPattern, &Waits),
    viewer: PlayerId,
    controller: PlayerId,
) -> String {
    if let EventPattern::StepBegins { step, active } = event {
        let anyone = matches!(active, PlayerExpr::EachPlayer);
        let mine = controller_of(active, controller);
        let whose: Option<String> = if anyone {
            Some(
                match waits.turn {
                    Some(NamedTurn::This) => "this turn\u{2019}s",
                    Some(NamedTurn::Next) => "the next turn\u{2019}s",
                    Some(NamedTurn::That) => "the extra turn\u{2019}s",
                    None => "the next",
                }
                .into(),
            )
        } else if let Some(who) = mine
            && waits.turn.is_none()
        {
            Some(format!("{} next", possessive(viewer, who)))
        } else {
            None
        };
        if let Some(whose) = whose {
            if *step == mtg_contracts::BeginningStep::EndOfCombat {
                return format!("At {whose} end of combat");
            }
            let step_str = if *step == mtg_contracts::BeginningStep::BeginningOfCombat {
                "combat".into()
            } else {
                beginning_step_label(*step)
            };
            return format!("At the beginning of {whose} {step_str}");
        }
    }
    // Its printed line, when the card has one to show, says for what.
    "Waits for something to happen".into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeDir {
    Up,
    Down,
    Control,
    Other,
}

fn change_direction(change: &ResolvedChange) -> ChangeDir {
    match change {
        ResolvedChange::PowerToughness { deltas } => {
            let mut only: Option<ChangeDir> = None;
            for d in deltas {
                let zero = Quantity::zero();
                let mut sum = d.power.clone();
                sum.add(&d.toughness);
                let dir = if d.power >= zero && d.toughness >= zero && sum > zero {
                    ChangeDir::Up
                } else if d.power <= zero && d.toughness <= zero && sum < zero {
                    ChangeDir::Down
                } else {
                    ChangeDir::Other
                };
                match only {
                    None => only = Some(dir),
                    Some(prev) if prev == dir => {}
                    Some(_) => return ChangeDir::Other,
                }
            }
            only.unwrap_or(ChangeDir::Other)
        }
        ResolvedChange::QualityProtection { .. } | ResolvedChange::GrantAbility { .. } => {
            ChangeDir::Up
        }
        ResolvedChange::AddKeywords { keywords } => {
            if keywords.is_empty() {
                ChangeDir::Other
            } else {
                ChangeDir::Up
            }
        }
        ResolvedChange::RemoveKeywords { .. }
        | ResolvedChange::ForbidKeywords { .. }
        | ResolvedChange::RemoveAllAbilities => ChangeDir::Down,
        ResolvedChange::Controller { .. }
        | ResolvedChange::Owners
        | ResolvedChange::Exchange { .. } => ChangeDir::Control,
        _ => ChangeDir::Other,
    }
}

fn continuous_mark(changes: &[ResolvedChange]) -> EffectMark {
    let mut only: Option<ChangeDir> = None;
    for ch in changes {
        let d = change_direction(ch);
        match only {
            None => only = Some(d),
            Some(prev) if prev == d => {}
            Some(_) => return EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral),
        }
    }
    match only {
        Some(ChangeDir::Up) => EffectMark::new(EffectMarkIcon::Up, EffectMarkTone::Good),
        Some(ChangeDir::Down) => EffectMark::new(EffectMarkIcon::Down, EffectMarkTone::Bad),
        Some(ChangeDir::Control) => EffectMark::new(EffectMarkIcon::Link, EffectMarkTone::Accent),
        _ => EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral),
    }
}

/// What a choice between continuous effects offers as one option.
pub(in crate::engine) fn option_text(
    viewer: PlayerId,
    changes: &[ResolvedChange],
) -> Option<String> {
    changes_text(viewer, changes, false, &[], |_, _| None)
}

/// The words for the colors a change sets or adds.
fn color_words(op: ChangeOp, colors: &[Color]) -> Option<Vec<String>> {
    match colors {
        [] | [Color::C] => (op == ChangeOp::Set).then(|| vec![Color::C.word().into()]),
        colors if colors.contains(&Color::C) => None,
        colors => Some(colors.iter().map(|&c| c.word().into()).collect()),
    }
}

fn change_text(
    change: &ResolvedChange,
    viewer: PlayerId,
    all: &[ResolvedChange],
    plural: bool,
    target_names: &[Option<String>],
) -> Option<String> {
    let verb = |one: &'static str, many: &'static str| if plural { many } else { one };
    let has = verb("has", "have");
    match change {
        ResolvedChange::PowerToughness { deltas } => {
            let pairs: Vec<String> = deltas
                .iter()
                .map(|d| format!("{}/{}", signed(&d.power), signed(&d.toughness)))
                .collect();
            if let Some(first) = pairs.first()
                && pairs.iter().all(|p| p == first)
            {
                return Some(first.clone());
            }
            let shown: Vec<String> = target_names
                .iter()
                .zip(&pairs)
                .filter_map(|(name, pair)| name.as_ref().map(|n| format!("{n} {pair}")))
                .collect();
            (!shown.is_empty()).then(|| shown.join(", "))
        }
        ResolvedChange::SetPowerToughness { power, toughness } => match (power, toughness) {
            (Some(p), Some(t)) => Some(format!("{has} base power and toughness {p}/{t}")),
            (Some(p), None) => Some(format!("{has} base power {p}")),
            (None, Some(t)) => Some(format!("{has} base toughness {t}")),
            (None, None) => None,
        },
        ResolvedChange::SwitchPowerToughness => Some("power and toughness switched".into()),
        ResolvedChange::QualityProtection { qualities } => Some(format!(
            "{} {}",
            verb("gains", "gain"),
            protection_text(qualities)
        )),
        ResolvedChange::AddKeywords { keywords } => (!keywords.is_empty()).then(|| {
            format!(
                "{} {}",
                verb("gains", "gain"),
                list(&granted_keywords(keywords))
            )
        }),
        ResolvedChange::RemoveKeywords { keywords } => (!keywords.is_empty()).then(|| {
            let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
            format!("{} {}", verb("loses", "lose"), list(&words))
        }),
        ResolvedChange::ForbidKeywords { keywords } => (!keywords.is_empty()).then(|| {
            let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
            format!("can\u{2019}t have {}", alternatives(&words))
        }),
        ResolvedChange::GrantAbility { .. } => {
            Some(format!("{} an ability", verb("gains", "gain")))
        }
        ResolvedChange::RemoveAllAbilities => {
            let other = (all.iter().skip_while(|c| *c != change)).any(|c| {
                matches!(
                    c,
                    ResolvedChange::AddKeywords { .. }
                        | ResolvedChange::QualityProtection { .. }
                        | ResolvedChange::GrantAbility { .. }
                )
            });
            Some(format!(
                "{} all {}abilities",
                verb("loses", "lose"),
                if other { "other " } else { "" }
            ))
        }
        ResolvedChange::Colors { op, colors } => {
            let does = match op {
                ChangeOp::Add => verb("is also", "are also"),
                ChangeOp::Set => verb("becomes", "become"),
            };
            Some(format!("{does} {}", list(&color_words(*op, colors)?)))
        }
        ResolvedChange::Types { types } => type_text(types, plural),
        ResolvedChange::Controller { player } => Some(if *player == viewer {
            "under your control".into()
        } else {
            format!("controlled by {}", player_name(viewer, *player))
        }),
        // CR 701.12b: the viewer's new card first, then by seat.
        ResolvedChange::Exchange { controllers } => {
            let mut given: Vec<(PlayerId, &String)> = (controllers.iter().zip(target_names))
                .filter_map(|(&player, name)| Some((player, name.as_ref()?)))
                .collect();
            given.sort_by_key(|(player, _)| (*player != viewer, player.0));
            let shown: Vec<String> = (given.iter())
                .map(|(player, name)| format!("{} {name}", controls(viewer, *player)))
                .collect();
            (!shown.is_empty()).then(|| shown.join(", "))
        }
        ResolvedChange::Owners => {
            Some(verb("under its owner's control", "under their owners' control").into())
        }
    }
}

/// What a layer-4 change outside the phrase for what a card becomes does.
fn type_text(change: &Change, plural: bool) -> Option<String> {
    let verb = |singular: &'static str, many: &'static str| if plural { many } else { singular };
    match change {
        Change::AddSupertype { supertype } => {
            Some(format!("{} {}", verb("is", "are"), supertype.word()))
        }
        Change::RemoveSupertype { supertype } => Some(format!(
            "{} {}",
            verb("isn\u{2019}t", "aren\u{2019}t"),
            supertype.word()
        )),
        Change::RemoveCardTypes { kinds } => {
            let words: Vec<String> = kinds.iter().map(|&k| kind_word(k).into()).collect();
            (!words.is_empty()).then(|| format!("no longer {}", list(&words)))
        }
        Change::Subtypes {
            op: ChangeOp::Set,
            family: SubtypeFamily::Creature,
            subtypes,
        } => (subtypes.listed()?.is_empty())
            .then(|| format!("{} all creature types", verb("loses", "lose"))),
        Change::AllCreatureTypes => Some(format!("{} all creature types", verb("has", "have"))),
        _ => None,
    }
}

/// Display name of an object for a specific viewer (matches `live-faces.ts` `faceOf`).
pub(in crate::engine) fn viewer_object_name(
    txn: &RulesTxn,
    viewer: PlayerId,
    object_id: ObjectId,
) -> Option<String> {
    let object = txn.current(object_id).ok()?;
    if !txn.visible_to(viewer, object) {
        return None;
    }
    if object.face_down.is_some() || object.exiled_face_down.is_some() {
        return Some(if object.zone == Zone::Exile {
            "Face-down card".into()
        } else {
            "Face-down".into()
        });
    }
    let identified = txn.object_identity_visible(viewer, object);
    if !identified {
        return Some("Unidentified card".into());
    }
    if let Some(token) = txn
        .state
        .rules
        .tokens
        .get(&object.top().card)
        .filter(|t| t.is_token(object))
    {
        let copied = txn.object_copied_oracle_id(object).ok()?;
        if copied.is_none() {
            return Some(token.generated_definition().ok()?.name.clone());
        }
    }
    // CR 709.5, 707.2: a Room, or a copy of one, has its open doors' names.
    if object.zone == Zone::Battlefield {
        let values = txn.copiable_values(CopiableView::Live(object.id)).ok()?;
        if let Some(lock) = values.lock() {
            let doors = lock.names(values.definition);
            return Some(if doors.is_empty() {
                "Locked Room".into()
            } else {
                doors.join(" // ")
            });
        }
    }
    let physical = txn.physical_definition(object.top().card).ok()?;
    let copied = txn.object_copied_oracle_id(object).ok()?;
    let card_def = copied
        .as_deref()
        .and_then(|oid| txn.prepared.catalog.definition_by_oracle_id(oid))
        .unwrap_or(physical);
    let faces = txn.visible_faces(object).ok().flatten();
    let active = faces.as_ref().map(|f| match f.active_face {
        Some(mtg_view::ViewCardFace::Back) => f.back_name.as_str(),
        _ => f.front_name.as_str(),
    });
    let published_names = txn.object_names(object).unwrap_or_default();
    let card_faces: Vec<&str> = std::iter::once(card_def.name.as_str())
        .chain(card_def.back_face.as_deref().map(|b| b.name.as_str()))
        .collect();
    let face_name = if let Some(active_name) = active {
        card_faces.iter().copied().find(|&f| f == active_name)
    } else if card_faces.len() == 1 {
        Some(card_faces[0])
    } else {
        let mut matching = card_faces
            .iter()
            .copied()
            .filter(|f| published_names.contains(f));
        match (matching.next(), matching.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    };
    let Some(face_name) = face_name else {
        return Some(
            active
                .map(str::to_owned)
                .or_else(|| {
                    txn.state
                        .rules
                        .tokens
                        .get(&object.top().card)
                        .filter(|t| t.is_token(object))
                        .and_then(|t| t.generated_definition().ok().map(|d| d.name.clone()))
                })
                .unwrap_or_else(|| "Unidentified card".into()),
        );
    };
    if let Some(f) = faces
        && card_faces.len() >= 2
        && f.layout == mtg_view::ViewFaceLayout::Split
        && (f.active_face == Some(mtg_view::ViewCardFace::Fused)
            || (f.active_face.is_none() && object.zone != Zone::Stack))
    {
        return Some(card_faces.join(" // "));
    }
    Some(face_name.to_owned())
}

/// Display name of an oracle ID (matches `names.oracle(oracleId)` in `live-play.ts`).
pub(in crate::engine) fn oracle_display_name(txn: &RulesTxn, oracle_id: &str) -> Option<String> {
    if oracle_id.is_empty() {
        return None;
    }
    let def = txn.prepared.catalog.definition_by_oracle_id(oracle_id)?;
    Some(match &def.back_face {
        Some(back) => format!("{} // {}", def.name, back.name),
        None => def.name.clone(),
    })
}

/// Display name of an effect's source (matches `names.source(origin).name` in `live-play.ts`).
pub(in crate::engine) fn effect_source_name<O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    source_obj: Option<ObjectId>,
    origin: Option<&VisibleEffectSource<O>>,
) -> String {
    let token = origin.and_then(|origin| origin.source_name.clone());
    // CR 113.7a: the source's own card before the one that lent its ability.
    let oracle_id = match origin {
        Some(origin) if token.is_none() => {
            (origin.source_oracle_id.as_deref()).unwrap_or(&origin.oracle_id)
        }
        _ => "",
    };
    if let Some(obj_id) = source_obj
        && let Ok(object) = txn.current(obj_id)
        && txn.visible_to(viewer, object)
    {
        let same_card = if oracle_id.is_empty() {
            true
        } else {
            let copied = txn.object_copied_oracle_id(object).ok().flatten();
            let physical_oid = txn
                .state
                .rules
                .cards
                .get(&object.top().card)
                .map(|c| c.oracle_id.as_str())
                .unwrap_or("");
            let is_named_apart = copied.as_deref().is_some_and(|c| c != oracle_id)
                || (copied.is_none() && physical_oid != oracle_id);
            !is_named_apart
        };
        if same_card && let Some(name) = viewer_object_name(txn, viewer, obj_id) {
            return name;
        }
    }
    token
        .or_else(|| oracle_display_name(txn, oracle_id))
        .unwrap_or_else(|| "Unidentified card".into())
}

fn object_hidden(txn: &RulesTxn, viewer: PlayerId, object_id: ObjectId) -> bool {
    let Ok(object) = txn.current(object_id) else {
        return true;
    };
    if !txn.visible_to(viewer, object)
        || object.face_down.is_some()
        || object.exiled_face_down.is_some()
    {
        return true;
    }
    !txn.object_identity_visible(viewer, object)
        || txn
            .state
            .rules
            .tokens
            .get(&object.top().card)
            .is_some_and(|t| t.is_token(object))
}

fn live_players(txn: &RulesTxn) -> Vec<PlayerId> {
    txn.state
        .rules
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| p.status == PlayerStatus::Live)
        .map(|(i, _)| PlayerId(i as u8))
        .collect()
}

fn every_player(players: &[PlayerId], live: &[PlayerId]) -> bool {
    !live.is_empty() && live.iter().all(|p| players.contains(p))
}

/// CR 611.2a, 603.7b: the end of what `player` made in turn `turn`, when a
/// point in the turn order ends it.
fn plain_duration(until: &Until, turn: u64, player: PlayerId) -> Option<VisibleDuration> {
    Some(match until {
        Until::EndOfTurn => VisibleDuration::EndOfTurn { turn },
        Until::EndOfCombat => VisibleDuration::EndOfCombat { turn },
        Until::ControllerNextTurn => VisibleDuration::UntilTurnOf { player },
        Until::EndOfControllerNextTurn => VisibleDuration::ThroughTurnOf { player, turn },
        Until::ControllerNextStep { step } => VisibleDuration::UntilStepOf {
            player,
            step: beginning_step_label(*step),
        },
        Until::AsLongAs { .. }
        | Until::DuringNextTurn
        | Until::NextLinkedExile
        | Until::Indefinite => return None,
    })
}

/// Build the flat display `VisibleEffect` for a waiting delayed trigger.
pub(in crate::engine) fn build_delayed_effect<H, O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: H,
    controller: PlayerId,
    source_obj: Option<ObjectId>,
    source_handle: Option<O>,
    oracle_id: Option<String>,
    text: Option<String>,
    event: (&EventPattern, &Waits),
    turn: u64,
    members: &[(ObjectId, O)],
) -> VisibleEffect<H, O>
where
    O: Clone,
{
    let cards: Vec<O> = members.iter().map(|(_, h)| h.clone()).collect();
    let all_bf = members
        .iter()
        .all(|(id, _)| txn.current(*id).is_ok_and(|o| o.zone == Zone::Battlefield));
    let noun = if all_bf { "permanents" } else { "cards" };
    let affects = if members.len() == 1 {
        viewer_object_name(txn, viewer, members[0].0)
    } else if !members.is_empty() {
        Some(format!("{} {noun}", members.len()))
    } else {
        None
    };
    let origin = VisibleEffectSource {
        source: source_handle.map(|h| VisibleTarget {
            legal: None,
            announced: h.clone(),
            current: Some(h),
        }),
        oracle_id: oracle_id.unwrap_or_default(),
        source_oracle_id: None,
        source_name: None,
        controller,
    };
    let _ = source_obj;
    VisibleEffect {
        handle,
        kind: VisibleEffectKind::DelayedTrigger,
        origin,
        duration: (event.1.until.as_ref())
            .and_then(|until| plain_duration(until, turn, controller))
            .unwrap_or(VisibleDuration::Indefinite {}),
        text: text.unwrap_or_else(|| delayed_event_text(event, viewer, controller)),
        affects,
        cards,
        players: vec![],
        table: false,
        mark: EffectMark::new(EffectMarkIcon::More, EffectMarkTone::Neutral),
        unmet: None,
        unmet_on: vec![],
        player_rule: None,
        additional_land_plays: None,
        removes_all_abilities: false,
        tap_unstable_ban: false,
        while_tapped: false,
    }
}

/// Build the flat display `VisibleEffect` for a resolved effect.
#[allow(clippy::too_many_arguments)]
pub(in crate::engine) fn build_resolved_effect<H, O>(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: H,
    origin: VisibleEffectSource<O>,
    source_obj: Option<ObjectId>,
    effect: &ResolvedEffect,
    pending: bool,
    target_view: &impl Fn(ObjectId) -> Result<(Option<ObjectId>, O), String>,
    set_views: &impl Fn(&[ObjectId]) -> Result<Vec<(usize, Option<ObjectId>, O)>, String>,
) -> Result<VisibleEffect<H, O>, String>
where
    O: Clone + PartialEq,
{
    let controller = effect.origin.controller;
    let source_name = effect_source_name(txn, viewer, source_obj, Some(&origin));
    let recipient_obj: Option<ObjectId> = match &effect.kind {
        ResolvedEffectKind::Replacement {
            replacement, bound, ..
        } if !matches!(replacement.event, ReplacedEvent::Damage(_)) => {
            match bound.objects().as_slice() {
                [target] => Some(*target),
                _ => None,
            }
        }
        ResolvedEffectKind::CantBeReplaced { bound, .. } => match bound.objects().as_slice() {
            [target] => Some(*target),
            _ => None,
        },
        ResolvedEffectKind::ActivationProhibition { target, .. }
        | ResolvedEffectKind::UntapSkip { target, .. } => Some(*target),
        ResolvedEffectKind::Combat {
            affects: CombatScope::Target { target },
            ..
        } => Some(*target),
        _ => None,
    };
    let recipient_name = recipient_obj.and_then(|id| viewer_object_name(txn, viewer, id));

    let duration = {
        let turn = effect.duration.turn;
        let player = effect.origin.controller;
        let until = &effect.duration.until;
        plain_duration(until, turn, player).unwrap_or_else(|| match until {
            Until::AsLongAs { cond } => VisibleDuration::AsLongAs {
                condition: format_condition(
                    cond,
                    viewer,
                    controller,
                    &source_name,
                    recipient_name.as_deref(),
                ),
                pending,
            },
            Until::DuringNextTurn => match effect.next_turn_of() {
                Some(player) => VisibleDuration::DuringNextTurnOf { player, pending },
                None => VisibleDuration::Indefinite {},
            },
            Until::NextLinkedExile => VisibleDuration::AsLongAs {
                condition: Some(format!("no other card is exiled with {source_name}")),
                pending,
            },
            _ => VisibleDuration::Indefinite {},
        })
    };

    let once_duration = matches!(
        duration,
        VisibleDuration::EndOfTurn { .. }
            | VisibleDuration::EndOfCombat { .. }
            | VisibleDuration::DuringNextTurnOf { pending: false, .. }
    ) || matches!(
        duration,
        VisibleDuration::ThroughTurnOf { player, turn }
            if txn.state.rules.active == Some(player) && turn < txn.state.rules.turn.number
    );

    let live = live_players(txn);
    let mut kind = VisibleEffectKind::Other;
    let text;
    let mut affects: Option<String> = None;
    let mut cards: Vec<O> = Vec::new();
    let mut players: Vec<PlayerId> = Vec::new();
    let mut table = false;
    let mark;
    let mut unmet: Option<String> = None;
    let mut unmet_on: Vec<VisibleUnmet<O>> = Vec::new();
    let mut player_rule: Option<VisiblePlayerRule> = None;
    let mut additional_land_plays: Option<Quantity> = None;
    let mut removes_all_abilities = false;
    let mut tap_unstable_ban = false;

    let one_target = |id: ObjectId| -> Result<(Vec<O>, Option<String>), String> {
        let (cur_id, h) = target_view(id)?;
        Ok(match cur_id {
            Some(oid) => (vec![h], viewer_object_name(txn, viewer, oid)),
            None => (vec![], None),
        })
    };

    match &effect.kind {
        ResolvedEffectKind::Replacement {
            replacement,
            bound,
            remaining,
        } => match (&replacement.event, &replacement.change) {
            (
                ReplacedEvent::Destroy {
                    regeneration: true, ..
                },
                _,
            ) => {
                mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Accent);
                text = "Regeneration shield".into();
                if let Some(target) = effect.kind.shields() {
                    (cards, affects) = one_target(target)?;
                }
            }
            (
                ReplacedEvent::Move {
                    object, from, to, ..
                },
                EventChange::Destination { to: instead, .. },
            ) => {
                mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
                text = move_event(from.as_ref(), to.as_ref())
                    .zip(destination_text(instead, &source_name))
                    .map(|(when, dest)| format!("If it would {when}, {dest} instead"))
                    .unwrap_or_else(|| fallback("Replacement", &source_name));
                let noun = |filter: &Pred| {
                    noun_phrase(filter, NounBase::Permanents, Some(viewer), controller)
                };
                match bound.objects().as_slice() {
                    [target] if object.named().is_some_and(|(_, rest)| rest.is_empty()) => {
                        let mut rows = set_views(std::slice::from_ref(target))?;
                        if let Some((_, Some(oid), h)) = rows.pop() {
                            cards = vec![h];
                            affects = viewer_object_name(txn, viewer, oid);
                        }
                    }
                    objects @ [_, ..] => {
                        let rows = set_views(objects)?;
                        cards = rows
                            .into_iter()
                            .filter_map(|(_, cur, h)| cur.map(|_| h))
                            .collect();
                        affects = object
                            .named()
                            .and_then(|(_, rest)| noun(&Pred(rest.to_vec())))
                            .map(|n| format!("{n} dealt damage this way"));
                    }
                    [] => {
                        affects = object.filter().and_then(|filter| noun(&filter));
                        table = true;
                    }
                }
            }
            (
                ReplacedEvent::Damage(event),
                change @ (EventChange::Prevent { .. }
                | EventChange::Redirect { .. }
                | EventChange::Amount { .. }),
            ) => {
                // The one object `scope` names, or the noun for what it describes.
                let described = |scope: &Scope, base: NounBase| match scope.named() {
                    Some((of, _)) => match bound.get(of) {
                        Some(replacement::Bound::One {
                            entity: TargetEntity::Object { object },
                        }) => one_target(*object),
                        Some(replacement::Bound::Objects { objects }) if !objects.is_empty() => {
                            one_target(objects[0])
                        }
                        _ => Ok((vec![], None)),
                    },
                    None => {
                        let noun = scope.filter().and_then(|filter| {
                            let filter = filter.without_named_controllers();
                            noun_phrase(&filter, base, Some(viewer), controller)
                        });
                        let of = (scope.controllers().next()).and_then(|who| bound.player(who));
                        let of =
                            of.map_or(String::new(), |of| format!(" {}", controls(viewer, of)));
                        Ok((vec![], noun.map(|noun| noun + &of)))
                    }
                };
                let by = match &event.by {
                    None => Some(String::new()),
                    Some(by) => {
                        (described(by, NounBase::Sources)?.1).map(|by| format!(" dealt by {by}"))
                    }
                };
                let mut on = vec![];
                match (&event.to, &event.involving) {
                    (Some(to), _) => {
                        if let Some(who) = &to.players
                            && !(to.announced().is_some() && bound.recipient(who).is_none())
                        {
                            players = affected_players(txn, controller, bound, who);
                            on.push(player_list(viewer, &players));
                        }
                        if let Some(scope) = &to.permanents {
                            let (named, noun) = described(scope, NounBase::Permanents)?;
                            cards = named;
                            on.extend(noun);
                        }
                    }
                    (None, Some(scope)) => {
                        let (named, noun) = described(scope, NounBase::Permanents)?;
                        cards = named;
                        on.extend(noun);
                    }
                    (None, None) => {
                        on.push("everyone".into());
                        table = true;
                    }
                }
                affects = (!on.is_empty()).then(|| on.join(" and "));
                let next = replacement.uses == mtg_contracts::kir::ReplacementUses::Next;
                let mut of = damage_kind_prefix(event.kind).to_string() + "damage";
                if event.involving.is_some() {
                    of += " dealt to and dealt by it";
                }
                if let EventChange::Amount { change } = change {
                    mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
                    text = by.map_or_else(
                        || fallback("Replacement", &source_name),
                        |by| capital(&format!("{of}{by} {}", changed_amount(change))),
                    );
                } else if let EventChange::Redirect { to } = change {
                    mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
                    let to = match damage_rules::bound_destination(to, bound) {
                        Some(DamageRecipient::Player { player }) => {
                            Some(player_inside(viewer, player))
                        }
                        Some(DamageRecipient::Permanent { object }) => one_target(object)?.1,
                        None => None,
                    };
                    let the = if next { "the next " } else { "" };
                    text = by.zip(to).map_or_else(
                        || fallback("Redirection", &source_name),
                        |(by, to)| capital(&format!("{the}{of}{by} is dealt to {to} instead")),
                    );
                } else {
                    kind = VisibleEffectKind::PreventDamage;
                    mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good);
                    let amount = match remaining {
                        Some(left) => format!("the next {left}"),
                        None if next => "the next".into(),
                        None => "all".into(),
                    };
                    let then = replacement.then.as_deref();
                    let after = prevention_followup(then, &source_name, viewer, controller);
                    text = by.map_or_else(
                        || fallback("Prevention", &source_name),
                        |by| format!("Prevent {amount} {of}{by}{after}"),
                    );
                }
            }
            (event, change) => {
                mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Accent);
                text = counted_event(event, change, &replacement.uses)
                    .unwrap_or_else(|| fallback("Replacement", &source_name));
                if let Some(who) = event.players().next() {
                    players = affected_players(txn, controller, bound, who);
                    affects = Some(player_list(viewer, &players));
                }
                if let Some(filter) = event.scopes().first().and_then(|scope| scope.filter()) {
                    affects = noun_phrase(&filter, NounBase::Permanents, Some(viewer), controller);
                    table = true;
                }
            }
        },
        ResolvedEffectKind::ActivationProhibition { target, abilities } => {
            mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            text = match abilities {
                ActivationBan::All => "Activated abilities can\u{2019}t be activated".into(),
                ActivationBan::NonMana => {
                    "Non-mana activated abilities can\u{2019}t be activated".into()
                }
            };
            (cards, affects) = one_target(*target)?;
        }
        ResolvedEffectKind::CantBeReplaced { event, bound } => {
            mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            text = match event {
                ReplacedEvent::Destroy {
                    regeneration: true, ..
                } => "Can\u{2019}t be regenerated".into(),
                _ => fallback("Restriction", &source_name),
            };
            for (_, current, handle) in set_views(&bound.objects())? {
                cards.extend(current.map(|_| handle));
            }
            affects = recipient_name.clone();
        }
        ResolvedEffectKind::UntapSkip { target, next, of } => {
            if *next {
                kind = VisibleEffectKind::UntapSkipNext;
            }
            mark = EffectMark::new(EffectMarkIcon::Lock, EffectMarkTone::Bad);
            let step = if *next {
                "next untap step"
            } else {
                "untap step"
            };
            let whose = match of {
                Some(player) => possessive(viewer, *player),
                None => "its controller\u{2019}s".into(),
            };
            text = format!("Doesn\u{2019}t untap during {whose} {step}");
            (cards, affects) = one_target(*target)?;
        }
        ResolvedEffectKind::Copy { targets, values } => {
            let target = targets.first().ok_or("copy effect on nothing")?;
            mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral);
            let copied_oid = txn.copied_name(viewer, *target, values)?;
            let copied = copied_oid
                .as_deref()
                .and_then(|oid| oracle_display_name(txn, oid))
                .or_else(|| {
                    let token = txn.copied_token_name(viewer, *target, values)?;
                    Some(token.to_owned())
                });
            text = match copied {
                Some(name) => format!("Copy of {name}"),
                None => fallback("Copy", &source_name),
            };
            if targets.len() == 1 {
                (cards, affects) = one_target(*target)?;
            } else {
                for (_, current, handle) in set_views(targets)? {
                    cards.extend(current.map(|_| handle));
                }
                affects = Some(format!("{} permanents", cards.len()));
            }
        }
        ResolvedEffectKind::Combat {
            affects: scope,
            rules,
        } => {
            mark = combat_mark(rules);
            let unnamed = || fallback("Combat restriction", &source_name);
            let said =
                |plural| combat_rules_text(txn, rules, plural, (viewer, controller), once_duration);
            match scope {
                CombatScope::Target { target } => {
                    text = said(false).map_or_else(unnamed, |said| capital(&said));
                    (cards, affects) = one_target(*target)?;
                }
                CombatScope::Matching { filter, of, except } => {
                    table = true;
                    affects = noun_phrase(filter, NounBase::Creatures, Some(viewer), controller)
                        .map(|noun| {
                            let other = if except.is_some() { "other " } else { "" };
                            let theirs = match of {
                                Some(player) if *player == viewer => " you control".into(),
                                Some(player) => {
                                    format!(" {} controls", player_name(viewer, *player))
                                }
                                None => String::new(),
                            };
                            format!("{other}{noun}{theirs}")
                        });
                    text = match (&affects, said(true)) {
                        (Some(noun), Some(said)) => format!("{} {said}", capital(noun)),
                        _ => unnamed(),
                    };
                }
            }
        }
        ResolvedEffectKind::Continuous {
            targets, changes, ..
        } => {
            kind = VisibleEffectKind::Continuous;
            removes_all_abilities = changes
                .iter()
                .any(|c| matches!(c, ResolvedChange::RemoveAllAbilities));
            let ordered = set_views(targets)?;
            // What a change gives each captured object, in the order shown.
            fn reordered<T: Clone, O>(
                each: &[T],
                ordered: &[(usize, Option<ObjectId>, O)],
            ) -> Result<Vec<T>, String> {
                (ordered.iter())
                    .map(|(i, _, _)| Ok(each.get(*i).cloned().ok_or("missing member change")?))
                    .collect()
            }
            let ordered_changes: Vec<ResolvedChange> = changes
                .iter()
                .map(|c| match c {
                    ResolvedChange::PowerToughness { deltas } => {
                        Ok(ResolvedChange::PowerToughness {
                            deltas: reordered(deltas, &ordered)?,
                        })
                    }
                    ResolvedChange::Exchange { controllers } => Ok(ResolvedChange::Exchange {
                        controllers: reordered(controllers, &ordered)?,
                    }),
                    other => Ok(other.clone()),
                })
                .collect::<Result<_, String>>()?;
            mark = continuous_mark(&ordered_changes);
            let live_members: Vec<(ObjectId, O)> = ordered
                .iter()
                .filter_map(|(_, cur, h)| cur.map(|id| (id, h.clone())))
                .collect();
            cards = live_members.iter().map(|(_, h)| h.clone()).collect();
            let target_names: Vec<Option<String>> = ordered
                .iter()
                .map(|(_, cur, _)| cur.and_then(|id| viewer_object_name(txn, viewer, id)))
                .collect();
            let plural = cards.len() > 1;
            // CR 113.10: the one quote the creating step printed, for a seat
            // that may know the source.
            let quote = |at: usize, change: &ResolvedChange| {
                let ResolvedChange::GrantAbility { step } = change else {
                    return None;
                };
                if origin.oracle_id.is_empty() {
                    return None;
                }
                let face = txn.face_definition(effect.origin.face_key()).ok()?;
                let line = face.source_labels.as_ref()?.clause(ClauseAt::Step {
                    step: *step,
                    change: u32::try_from(at).ok()?,
                })?;
                let gains = if plural { "gain" } else { "gains" };
                Some(format!("{gains} \u{201c}{line}\u{201d}"))
            };
            text = changes_text(viewer, &ordered_changes, plural, &target_names, quote)
                .unwrap_or_else(|| fallback("Effect", &source_name));
            affects = if live_members.len() == 1 {
                viewer_object_name(txn, viewer, live_members[0].0)
            } else if !live_members.is_empty() {
                Some(format!("{} permanents", live_members.len()))
            } else {
                None
            };
            if !pending {
                (unmet, unmet_on) =
                    compute_unmet_keywords(txn, viewer, &ordered_changes, &live_members)?;
            }
        }
        ResolvedEffectKind::AdditionalLandPlays { count } => {
            kind = VisibleEffectKind::AdditionalLandPlays;
            additional_land_plays = Some(count.clone());
            mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
            let who = controller;
            let what = if *count == Quantity::from(1) {
                "an additional land".into()
            } else {
                format!("{count} additional lands")
            };
            text = format!("{} may play {what}", player_name(viewer, who));
            players = vec![who];
        }
        ResolvedEffectKind::PlayerKeywords {
            players: ps,
            keywords,
        } => {
            kind = VisibleEffectKind::PlayerRule;
            mark = EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good);
            players = ps.clone();
            let have = if ps.len() == 1 && ps[0] != viewer {
                "has"
            } else {
                "have"
            };
            let words: Vec<String> = keywords.iter().copied().map(keyword_name).collect();
            let does = format!("{have} {}", list(&words));
            let every = every_player(ps, &live);
            player_rule = Some(VisiblePlayerRule {
                does: does.clone(),
                every,
                solo_capital: false,
            });
            if every {
                text = format!("Players {does}");
                affects = Some("everyone".into());
                table = true;
            } else {
                text = players_text(viewer, ps, &does);
            }
        }
        ResolvedEffectKind::MaximumHandSize {
            players: ps,
            change,
        } => {
            kind = VisibleEffectKind::PlayerRule;
            mark = EffectMark::new(EffectMarkIcon::Shift, EffectMarkTone::Neutral);
            players = ps.clone();
            let have = if ps.len() == 1 && ps[0] != viewer {
                "has"
            } else {
                "have"
            };
            let does = match change {
                HandSizeChange::Unlimited => format!("{have} no maximum hand size"),
                HandSizeChange::Set { size } => format!("{have} a maximum hand size of {size}"),
                HandSizeChange::Adjust { delta } => {
                    format!("{have} {} to maximum hand size", signed(delta))
                }
            };
            let every = every_player(ps, &live);
            player_rule = Some(VisiblePlayerRule {
                does: does.clone(),
                every,
                solo_capital: false,
            });
            if every {
                text = format!("Players {does}");
                affects = Some("everyone".into());
                table = true;
            } else {
                text = players_text(viewer, ps, &does);
            }
        }
        ResolvedEffectKind::PlayerRestriction {
            players: ps,
            action,
        } => {
            kind = VisibleEffectKind::PlayerRule;
            mark = match action {
                PlayerAction::Cast { .. }
                | PlayerAction::PlayLand { .. }
                | PlayerAction::Activate { .. } => {
                    EffectMark::new(EffectMarkIcon::Ban, EffectMarkTone::Bad)
                }
                PlayerAction::GainLife => {
                    EffectMark::new(EffectMarkIcon::Nolife, EffectMarkTone::Bad)
                }
                PlayerAction::WinGame => {
                    EffectMark::new(EffectMarkIcon::Close, EffectMarkTone::Bad)
                }
                PlayerAction::LoseLife | PlayerAction::LoseGame => {
                    EffectMark::new(EffectMarkIcon::Shield, EffectMarkTone::Good)
                }
            };
            if let PlayerAction::Activate {
                sources: Some(filter),
                ..
            } = action
            {
                // Conservative: flag if not tap-stable even when counters move.
                tap_unstable_ban = !crate::query::production::tap_stable(filter, true);
            }
            players = ps.clone();
            let every = every_player(ps, &live);
            match player_action_text(action, viewer, controller) {
                None => {
                    text = fallback("Rule", &source_name);
                    affects = Some(player_list(viewer, ps));
                }
                Some(does) => {
                    player_rule = Some(VisiblePlayerRule {
                        does: does.clone(),
                        every,
                        solo_capital: true,
                    });
                    if every {
                        text = format!("Players {does}");
                        affects = Some("everyone".into());
                        table = true;
                    } else {
                        text = capital(&does);
                        affects = Some(player_list(viewer, ps));
                    }
                }
            }
        }
        ResolvedEffectKind::DamageCantBePrevented { kind: dk } => {
            mark = EffectMark::new(EffectMarkIcon::Bolt, EffectMarkTone::Bad);
            text = capital(&format!(
                "{}damage can\u{2019}t be prevented",
                damage_kind_prefix(*dk)
            ));
            affects = Some("everyone".into());
            table = true;
        }
        ResolvedEffectKind::SpellRule {
            caster,
            spells,
            from,
            next,
            gives,
            ..
        } => {
            mark = EffectMark::new(EffectMarkIcon::Plus, EffectMarkTone::Good);
            players = vec![*caster];
            affects = Some(player_name(viewer, *caster));
            let casts = if *caster == viewer {
                "you cast".into()
            } else {
                format!("{} casts", player_name(viewer, *caster))
            };
            let zone = cast_zone(*from, *caster, viewer);
            // The printed line that gives the ability, as the effect's own.
            let line = match gives {
                &SpellGift::Trigger { step } => txn.granted_line(
                    ability_layers::GrantKey::Effect {
                        effect: EffectKey::Resolved { id: effect.id },
                        step,
                        change: 0,
                    },
                    Some(effect.origin.face_key()),
                    true,
                ),
                _ => None,
            };
            if let Some(line) = line {
                // CR 109.5: the line's "you" is its caster.
                text = if *caster == viewer {
                    line
                } else {
                    format!("{}: {line}", player_name(viewer, *caster))
                };
            } else {
                let noun = |base| match noun_phrase(spells, base, Some(viewer), controller) {
                    None if !spells.is_empty() => None,
                    noun => Some(noun.unwrap_or_else(|| "spells".into())),
                };
                let base = if *next {
                    NounBase::Spell
                } else {
                    NounBase::Spells
                };
                match noun(base) {
                    None => text = fallback("Rule", &source_name),
                    Some(noun) => {
                        let one =
                            |single: &str, many: &str| if *next { single } else { many }.to_owned();
                        let gift = match gives {
                            SpellGift::CantBeCountered => "can't be countered".into(),
                            SpellGift::TapPayment { keyword } => format!(
                                "{} {}",
                                one("has", "have"),
                                mtg_view::TapPayKind::from(*keyword).as_str()
                            ),
                            SpellGift::Trigger { .. } => {
                                format!("{} an ability from {source_name}", one("gains", "gain"))
                            }
                            SpellGift::Option { .. } => {
                                format!("can be cast for another cost with {source_name}")
                            }
                            SpellGift::Follows { does } => match does.counters() {
                                [one] => format!(
                                    "enters with {} additional {} counters",
                                    one.amount
                                        .as_fixed()
                                        .map_or_else(String::new, ToString::to_string),
                                    decision_context::counter_name(&one.counter)
                                ),
                                _ => format!("is changed by {source_name}"),
                            },
                            SpellGift::AsThoughFlash => {
                                format!("can be cast as though {} flash", one("it had", "they had"))
                            }
                            SpellGift::Cost { change, times } => {
                                let mana = change.mana();
                                let mana = match times {
                                    Some(times) => mana.times(times).ok(),
                                    None => Some(mana.clone()),
                                };
                                format!(
                                    "{} {} {} to cast",
                                    one("costs", "cost"),
                                    mana.map(|mana| decision_context::mana_symbols(&mana))
                                        .unwrap_or_default(),
                                    match change {
                                        ManaChange::Reduce { .. } => "less",
                                        ManaChange::Increase { .. } => "more",
                                    }
                                )
                            }
                        };
                        let noun = if *next {
                            format!("The next {noun}")
                        } else {
                            capital(&noun)
                        };
                        text = format!("{noun} {casts}{zone} {gift}");
                    }
                }
            }
        }
        ResolvedEffectKind::Permit {
            permit,
            players: named,
            objects,
            of: _,
            used: _,
            over: _,
        } => {
            let (action, cost) = (&permit.action, &permit.price);
            mark = EffectMark::new(EffectMarkIcon::Play, EffectMarkTone::Accent);
            let ordered = set_views(objects)?;
            let live_objs: Vec<(ObjectId, O)> = ordered
                .iter()
                .filter_map(|(_, cur, h)| cur.map(|id| (id, h.clone())))
                .collect();
            cards = live_objs.iter().map(|(_, h)| h.clone()).collect();
            players = match permit.who {
                PermitHolder::Is(_) => named.clone(),
                // CR 701.65a: each card's own owner.
                PermitHolder::Owner => (objects.iter())
                    .filter_map(|id| txn.state.rules.cards.get(&id.card).map(|card| card.owner))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            };
            let verb = match action {
                PlayAction::Play => "play",
                PlayAction::Cast => "cast",
            };
            let exile = !matches!(permit.cards, SetExpr::Matching { .. } | SetExpr::One { .. });
            let origin_str = match exile {
                true => "exile".into(),
                false => format!("{} graveyard", own(viewer, controller)),
            };
            let subject = match players[..] {
                [player] => format!("{} may {verb}", player_name(viewer, player)),
                _ if permit.who == PermitHolder::Owner => format!("Each owner may {verb}"),
                _ => format!("Each player may {verb}"),
            };
            let perm_text = if !objects.is_empty() {
                let n = live_objs.len();
                // CR 611.2a: with no stated end, it lasts as long as its cards stay.
                let lasts = match (exile, &effect.duration.until) {
                    (true, Until::Indefinite) if n == 1 => " while it remains exiled",
                    (true, Until::Indefinite) => " while they remain exiled",
                    _ => "",
                };
                let said = if n == 0 {
                    None
                } else {
                    let seen: Option<Vec<String>> = if n <= 3 {
                        live_objs
                            .iter()
                            .map(|(id, _)| {
                                if object_hidden(txn, viewer, *id) {
                                    None
                                } else {
                                    viewer_object_name(txn, viewer, *id)
                                }
                            })
                            .collect()
                    } else {
                        None
                    };
                    let unique = seen
                        .as_ref()
                        .is_some_and(|s| s.iter().collect::<BTreeSet<_>>().len() == s.len());
                    if let Some(names) = seen.filter(|_| unique) {
                        Some(format!("{subject} {} from {origin_str}", list(&names)))
                    } else if exile {
                        Some(format!(
                            "{subject} {}",
                            if n == 1 {
                                "an exiled card".into()
                            } else {
                                format!("{n} exiled cards")
                            }
                        ))
                    } else {
                        Some(format!(
                            "{subject} {} from {origin_str}",
                            if n == 1 {
                                "a card".into()
                            } else {
                                format!("{n} cards")
                            }
                        ))
                    }
                };
                said.map(|said| said + lasts)
            } else if !permit.spell.is_empty() {
                let base = match action {
                    PlayAction::Cast => NounBase::Spells,
                    PlayAction::Play => NounBase::Cards,
                };
                noun_phrase(&permit.spell, base, Some(viewer), controller)
                    .map(|noun| format!("{subject} {noun} from {origin_str}"))
            } else {
                None
            };
            let paid = match permit.spend {
                Some(SpendAs::AnyColor) => ", spending mana as though it were any color",
                Some(SpendAs::AnyType) => ", spending mana of any type",
                None => "",
            };
            // CR 702.34a: a granted flashback is more than a permission to cast.
            let flashback = cost.as_ref().is_some_and(|cost| cost.exiles());
            let perm_text = perm_text.map(|t| t + if flashback { " with flashback" } else { "" });
            let price =
                cost.as_ref()
                    .map_or_else(String::new, |cost| {
                        match decision_context::price_words(cost) {
                            words if words.is_empty() || cost.own_mana() => String::new(),
                            words => format!(" for {words}"),
                        }
                    });
            text =
                perm_text.unwrap_or_else(|| fallback("Permission", &source_name)) + &price + paid;
        }
    }

    Ok(VisibleEffect {
        handle,
        kind,
        origin,
        duration,
        text,
        affects,
        cards,
        players,
        table,
        mark,
        unmet,
        unmet_on,
        player_rule,
        additional_land_plays,
        removes_all_abilities,
        tap_unstable_ban,
        while_tapped: matches!(&effect.duration.until, Until::AsLongAs { cond }
            if cond.requires_tapped_source()),
    })
}

/// Port of `unmetKeywords` in `live-effects.ts`.
fn compute_unmet_keywords<O: Clone + PartialEq>(
    txn: &RulesTxn,
    viewer: PlayerId,
    changes: &[ResolvedChange],
    live_members: &[(ObjectId, O)],
) -> Result<(Option<String>, Vec<VisibleUnmet<O>>), String> {
    let given: Vec<Keyword> = changes
        .iter()
        .flat_map(|c| match c {
            ResolvedChange::AddKeywords { keywords } => keywords.as_slice(),
            _ => &[],
        })
        .cloned()
        .collect();
    let qualities: Vec<&Pred> = changes
        .iter()
        .flat_map(|c| match c {
            ResolvedChange::QualityProtection { qualities } => qualities.iter().collect(),
            _ => vec![],
        })
        .collect();
    if given.is_empty() && qualities.is_empty() {
        return Ok((None, vec![]));
    }
    // Preserve insertion order of distinct `text` keys (matching JS Map).
    let mut says: Vec<(String, Vec<(ObjectId, O)>)> = Vec::new();
    let mut push_say = |text: String, pair: (ObjectId, O)| {
        if let Some((_, list)) = says.iter_mut().find(|(t, _)| *t == text) {
            list.push(pair);
        } else {
            says.push((text, vec![pair]));
        }
    };

    if !given.is_empty() {
        for (oid, handle) in live_members {
            let Ok(obj) = txn.current(*oid) else { continue };
            if obj.zone != Zone::Battlefield || obj.phased_out.is_some() {
                continue;
            }
            let held = attachments::current_abilities::<Keyword>(txn, *oid, None)?;
            let missing: Vec<Keyword> = given
                .iter()
                .filter(|kw| !held.keywords.contains(kw))
                .cloned()
                .collect();
            if missing.is_empty() {
                continue;
            }
            let mut causes: Vec<String> = Vec::new();
            for other in &txn.state.rules.effects {
                if let ResolvedEffectKind::Continuous {
                    targets,
                    changes: other_changes,
                    ..
                } = &other.kind
                    && targets.contains(oid)
                    && other_changes.iter().any(|c| {
                        matches!(c, ResolvedChange::ForbidKeywords { keywords } if missing.iter().all(|kw| keywords.iter().any(|k| kw.name.counts_as(*k))))
                    })
                {
                    let other_src = txn
                        .effect_origin_view::<ObjectHandle>(viewer, &EffectKey::Resolved { id: other.id })
                        .ok();
                    let name = effect_source_name(
                        txn,
                        viewer,
                        txn.current(other.origin.source).ok().map(|o| o.id),
                        other_src.as_ref(),
                    );
                    if !causes.contains(&name) {
                        causes.push(name);
                    }
                }
            }
            let cause_suffix = if causes.is_empty() {
                String::new()
            } else {
                format!(" ({})", list(&causes))
            };
            let text = format!(
                "no {} now{cause_suffix}",
                alternatives(&granted_keywords(&missing))
            );
            push_say(text, (*oid, handle.clone()));
        }
    }

    if !qualities.is_empty() {
        for (oid, handle) in live_members {
            let Ok(obj) = txn.current(*oid) else { continue };
            if obj.zone != Zone::Battlefield || obj.phased_out.is_some() || obj.face_down.is_some()
            {
                continue;
            }
            let held = attachments::current_abilities::<Keyword>(txn, *oid, None)?;
            let missing: Vec<Pred> = qualities
                .iter()
                .filter(|q| !held.qualities.contains(q))
                .map(|q| (*q).clone())
                .collect();
            if missing.is_empty() {
                continue;
            }
            let text = format!("no {} now", protection_text(&missing));
            push_say(text, (*oid, handle.clone()));
        }
    }

    if says.is_empty() {
        return Ok((None, vec![]));
    }

    let lines: Vec<String> = says
        .iter()
        .map(|(text, on)| {
            if on.len() == live_members.len() {
                capital(text)
            } else if on.len() == 1 {
                format!(
                    "{}: {text}",
                    viewer_object_name(txn, viewer, on[0].0).unwrap_or_default()
                )
            } else {
                format!("{} permanents: {text}", on.len())
            }
        })
        .collect();

    let mut unmet_on = Vec::new();
    for (oid, handle) in live_members {
        let own_texts: Vec<&str> = says
            .iter()
            .filter(|(_, on)| on.iter().any(|(id, _)| id == oid))
            .map(|(t, _)| t.as_str())
            .collect();
        if !own_texts.is_empty() {
            unmet_on.push(VisibleUnmet {
                object: handle.clone(),
                text: capital(&own_texts.join("; ")),
            });
        }
    }

    Ok((Some(lines.join("; ")), unmet_on))
}

pub(in crate::engine) fn granted_ability_meta(
    ability: crate::query::GrantedRef<'_>,
) -> Option<(mtg_view::GrantedAbilityKind, bool, bool)> {
    use crate::query::GrantedRef as G;
    Some(match ability {
        G::Mana(m) => (
            mtg_view::GrantedAbilityKind::Mana,
            crate::query::production::mana_reads_pt(m),
            false,
        ),
        G::Activated(_) => (mtg_view::GrantedAbilityKind::Activated, false, false),
        G::Triggered(t) => (
            mtg_view::GrantedAbilityKind::Triggered,
            false,
            crate::query::production::triggers_on_mana_tap(t, |_| Some(())).unwrap_or(true),
        ),
        // It is shown as the keywords it gives while its condition holds, or
        // by the name it came with.
        G::Static(_) => return None,
    })
}
