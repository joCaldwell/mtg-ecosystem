//! Restricted mana pool keys, chips, and spend-rule labels.
use crate::engine::PlayerId;
use mtg_contracts::mana_spend::CostMark;
use mtg_contracts::{ManaKind, ManaPurchase, ManaSpendEffect, ManaUnit, ManaUnitRule};
use mtg_view::{VisibleMana, VisibleManaRule};

use super::phrases::{NounBase, cast_zone, noun_phrase};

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
