//! CR 113.10a: what an object may be given in quotes. It is whatever a card
//! can print: each ability is checked as the ability of a bare object that
//! can have it, less what no ability apart from its card can do.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::lasting::{Holder, Holders};
use super::*;
use crate::{Definition, FunctioningZone};
use std::borrow::Cow;

type Given = Result<(), String>;

fn refused(why: &str) -> Given {
    Err(format!("given:{why}"))
}

/// Whether what `to` names may be given `ability`, and why not.
pub(super) fn given(ability: &GrantedAbility, to: &Holders<'_>) -> Given {
    let zone = match to.holder {
        Holder::Exiled => FunctioningZone::Exile,
        // CR 113.6b: "this card has" in the graveyard its static works in.
        Holder::FromGraveyard if *to.scope == Scope::Source => FunctioningZone::Graveyard,
        Holder::Elsewhere | Holder::Spell | Holder::Entering => return refused("zone"),
        _ => FunctioningZone::Battlefield,
    };
    let holder = holder_of(to, ability);
    // CR 602.2, 605.3a: paying would take the ability from what pays.
    let paid = |cost: &Cost| {
        let taps = cost.terms.taps_source()
            || (cost.terms.all_things()).any(|things| things.act == Act::Tap);
        match taps && to.scope.filter().is_some_and(|f| reads_tapped(&f)) {
            true => refused("lost_as_paid"),
            false => Ok(()),
        }
    };
    match ability {
        GrantedAbility::Mana(a) => {
            if zone != FunctioningZone::Battlefield {
                return refused("zone");
            }
            mana_apart(a)?;
            // The place of the steps after the mana is a printed one's.
            if a.then.is_some() {
                return refused("mana:steps");
            }
            check::check_printed_mana(&holder, a)?;
            paid(a.cost())
        }
        GrantedAbility::Activated(a) => {
            if a.functioning_zone != zone {
                return refused("zone");
            }
            if zone == FunctioningZone::Battlefield {
                activated_apart(a)?;
            }
            tiers::given_activation(&holder, a)?;
            paid(a.cost())
        }
        GrantedAbility::Triggered(a) => given_trigger(a, zone, &holder),
        GrantedAbility::Static(a) => given_static(a, to, zone, &holder),
    }
}

/// CR 114.4: whether an emblem may have `ability`. It has no
/// characteristics, so nothing the ability says names its source.
pub(super) fn emblem_trigger(a: &crate::TriggeredAbility) -> Given {
    if a.functioning_zone != FunctioningZone::Command {
        return refused("zone");
    }
    if a.condition.match_if().is_some()
        || a.condition.intervening_if().is_some()
        || a.condition.once_each_turn()
    {
        return refused("emblem:condition");
    }
    if a.condition.event_alternatives().any(|event| {
        event.object().is_some_and(check::names_object)
            || event.any(|one| {
                (one.act == EventAct::Casts && one.thing().aims_at_source())
                    || matches!(
                        one.act,
                        EventAct::BecomesTarget
                            | EventAct::TapsForMana
                            | EventAct::TurnedFaceUp
                            | EventAct::Transforms
                            | EventAct::Mutates
                            | EventAct::GainsMark
                    )
            })
    }) {
        return refused("emblem:event");
    }
    let held = crate::TriggeredAbility {
        functioning_zone: FunctioningZone::Battlefield,
        ..a.clone()
    };
    trigger(&held, &bare(CardKind::Enchantment, None), true)
}

/// [`emblem_trigger`] for a static ability (CR 604.1, 611.3).
pub(super) fn emblem_static(a: &crate::StaticAbility) -> Given {
    if a.functioning_zone != FunctioningZone::Command {
        return refused("zone");
    }
    let held = crate::StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: a.effect.clone(),
    };
    if names_holder(&held.effect) {
        return refused("emblem:names_source");
    }
    match &held.effect {
        // CR 613.6: no card carries a layer-4 set to later layers, so a type
        // change is the effect's only layer.
        StaticEffect::Continuous(lasting) => {
            let changes = &lasting.changes;
            let early = |c: &Change| c.layer() < Layer::Ability;
            let supertype = |c: &Change| matches!(c, Change::AddSupertype { .. });
            if changes.iter().any(early) && !changes.iter().all(supertype) {
                return refused("layer");
            }
        }
        StaticEffect::Rule {
            rule: Rule::Replacement { .. } | Rule::Off { .. } | Rule::Mark { .. },
            ..
        }
        | StaticEffect::EntersTapped { .. }
        | StaticEffect::EntersWithCounters { .. } => return refused("emblem:rule"),
        _ => {}
    }
    apart(&held.effect)?;
    held.validate_static(&bare(CardKind::Enchantment, None))
}

/// A permanent with no text that is among the holders of a grant, or can be.
fn holder_of(to: &Holders<'_>, ability: &GrantedAbility) -> Definition {
    // CR 702.122a: crew animates its holder even if it became a
    // Vehicle in the same continuous effect that granted this ability.
    if matches!(ability,GrantedAbility::Activated(a) if a.counts_as(crate::KeywordAbility::Crew)) {
        return bare(CardKind::Artifact, Some("Vehicle"));
    }
    // CR 606.1: only a planeswalker's own ability is a loyalty ability here.
    if matches!(ability, GrantedAbility::Activated(a) if a.cost().terms.is_loyalty())
        && to.requires(CardKind::Planeswalker)
    {
        return bare(CardKind::Planeswalker, None);
    }
    let attached = match ability {
        GrantedAbility::Static(a) => {
            matches!(&a.effect, StaticEffect::Continuous(l) if l.hold.scope.attachment().is_some())
                || matches!(&a.effect, StaticEffect::Rule { rule, .. }
                    if rule.scopes().iter().any(|s| s.attachment().is_some()))
        }
        GrantedAbility::Activated(a) => a.counts_as(crate::KeywordAbility::Equip),
        _ => false,
    };
    match attached {
        // CR 301.5: "Clues you control are Equipment and have …".
        true => bare(CardKind::Artifact, Some("Equipment")),
        false if to.requires(CardKind::Land) && !to.creature => bare(CardKind::Land, None),
        false => bare(CardKind::Creature, None),
    }
}

fn bare(kind: CardKind, subtype: Option<&str>) -> Definition {
    let size = (kind == CardKind::Creature).then(|| Quantity::from(1i64));
    crate::predefined_tokens::bare_definition(kind, subtype, size)
}

fn reads_tapped(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Marked { .. } | Atom::Tapped | Atom::Untapped => true,
        atom => atom.parts().iter().any(reads_tapped),
    })
}

/// CR 607.5a: whether a trigger reads what its giver recorded is told by the
/// bare holder, which recorded nothing.
fn given_trigger(a: &crate::TriggeredAbility, zone: FunctioningZone, holder: &Definition) -> Given {
    if a.functioning_zone != zone {
        return refused("zone");
    }
    trigger(a, holder, false)
}

fn trigger(a: &crate::TriggeredAbility, holder: &Definition, emblem: bool) -> Given {
    let Some(event) = a.condition.event() else {
        return refused("trigger:state");
    };
    // Each of these keeps a row under a printed ability's place.
    if a.chapter.is_some() || a.modal.is_some() || a.condition.action_once_each_turn() {
        return refused("trigger:printed_only");
    }
    if (event.alternatives()).any(|event| matches!(event, EventPattern::ManaSpent { .. })) {
        return refused("trigger:mana_spent");
    }
    let creates = statics::creates_trigger(&a.program);
    let admitted = match emblem {
        false => !statics::granted_creator_refused(&a.program, event),
        true => {
            matches!(
                a.program.instructions.as_slice(),
                [crate::Instruction::Kernel {
                    node: Node::Delayed { take, .. },
                    ..
                }] if matches!(take.as_slice(), [Take {
                    from: Past::Event { role: EventObjectRole::Other },
                    ..
                }])
            ) && event.supplies_battlefield_object(EventObjectRole::Other)
        }
    };
    if creates && !admitted {
        return refused("trigger:creates");
    }
    tiers::given_trigger(holder, a)
}

fn given_static(
    a: &crate::StaticAbility,
    to: &Holders<'_>,
    zone: FunctioningZone,
    holder: &Definition,
) -> Given {
    if zone != FunctioningZone::Battlefield || a.functioning_zone != zone {
        return refused("zone");
    }
    apart(&a.effect)?;
    if let StaticEffect::Continuous(lasting) = &a.effect {
        let changes = &lasting.changes;
        // CR 613.6: what gives it applies in layer 6 and finds its holders
        // once.
        if changes.iter().any(|c| c.layer() < Layer::Ability) {
            return refused("layer");
        }
        if changes.iter().any(Change::takes_away) {
            return refused("removes");
        }
        // CR 613.8b: its giver waits for every other change to abilities.
        let waits = |f: Cow<'_, Pred>| f.needs().waits_for(Layer::Ability);
        if changes.iter().any(|c| c.layer() == Layer::Ability)
            && to.scope.filter().is_some_and(waits)
        {
            return refused("order");
        }
        // A quote in a quote is a mana ability; anything on the stack would
        // name a grant inside two others.
        for change in changes {
            match change {
                Change::GrantAbility {
                    ability: GrantedAbility::Mana(_),
                } => {}
                Change::GrantAbility { .. } => return refused("quoted:depth"),
                Change::AbilitiesOf { .. } => return refused("borrows"),
                _ => {}
            }
        }
    }
    a.validate_static(holder)
}

/// Whether a static ability works apart from the card that says it.
fn apart(effect: &StaticEffect) -> Given {
    match effect {
        StaticEffect::DefinePowerToughness { .. } => refused("defining"),
        // CR 607.2a: the cards are its giver's.
        effect if reads_exiled(effect) => refused("linked"),
        StaticEffect::EntersTapped { affects, .. }
        | StaticEffect::EntersWithCounters { affects, .. }
            if *affects != Scope::Source =>
        {
            Ok(())
        }
        // CR 614.12: counters of its own, read without its cast.
        StaticEffect::EntersWithCounters {
            amount,
            condition,
            keywords,
            ..
        } => {
            let damage = |c: &Cond| {
                c.entry_history_test()
                    .is_some_and(|(query, ..)| query.entry_damage())
            };
            let counted = match amount {
                Amount::Fixed { value } => *value > Quantity::zero(),
                Amount::History { query } => query.entry_damage() && condition.is_none(),
                _ => false,
            };
            let keywords = statics::entry_keywords(keywords);
            match counted && condition.as_ref().is_none_or(damage) && keywords {
                true => Ok(()),
                false => refused("entry"),
            }
        }
        StaticEffect::Continuous(lasting) if lasting.changes.is_empty() => refused("empty"),
        StaticEffect::Continuous(_) => Ok(()),
        StaticEffect::Rule { rule, .. } => match rule {
            Rule::CostContribution { .. }
            | Rule::RevealAsDrawn
            | Rule::LinkedExileLook
            | Rule::RestrictStackActions => refused("rule"),
            Rule::Replacement { replacement } if replacement.then.is_some() => {
                refused("rule:steps")
            }
            // Their abilities are named by a printed static's place.
            Rule::SpellAbility(gift)
                if gift.gives.trigger().is_some()
                    || matches!(gift.gives, SpellRuleGift::Option(_)) =>
            {
                refused("rule:gift")
            }
            // CR 508.1g: so is the offer an attacker makes.
            Rule::Combat { rules, .. } if rules.iter().any(CombatRule::optional) => {
                refused("rule:offer")
            }
            Rule::Permit(permit) if !permit.then.is_empty() => refused("rule:then"),
            _ => Ok(()),
        },
        _ => refused("entry"),
    }
}

/// Whether any object of a static ability's own wire is `wanted`. The operand
/// types nest too many ways for one typed walk, and every form is tagged.
fn any_form(effect: &StaticEffect, wanted: &impl Fn(&str, &str) -> bool) -> bool {
    let mut effect = effect.clone();
    // What it gives names its own holder.
    if let StaticEffect::Continuous(lasting) = &mut effect {
        (lasting.changes).retain(|c| !matches!(c, Change::GrantAbility { .. }));
    }
    let value = serde_json::to_value(&effect).expect("a static ability serializes");
    crate::remembered::any_object(&value, &|object| {
        (object.iter()).any(|(tag, value)| value.as_str().is_some_and(|name| wanted(tag, name)))
    })
}

fn reads_exiled(effect: &StaticEffect) -> bool {
    any_form(effect, &|tag, name| (tag, name) == ("past", "linked"))
}

fn names_holder(effect: &StaticEffect) -> bool {
    any_form(effect, &|tag, name| match tag {
        "ref" => matches!(
            name,
            "source" | "attached_to" | "attached_player" | "grantor"
        ),
        "scope" => name == "source",
        _ => false,
    })
}

/// CR 113.6, 607.5a: whether an activated ability of a card works as
/// another object's. It works on the battlefield and reads nothing its own
/// card's other abilities recorded.
pub fn activated_apart(a: &crate::ActivatedAbility) -> Result<(), String> {
    let conditions = (a.restriction.iter())
        .filter_map(|r| r.condition.as_ref())
        .chain(a.cost_changes.iter().filter_map(|c| c.when.as_ref()));
    if a.functioning_zone != FunctioningZone::Battlefield {
        return refused("zone");
    }
    let links = conditions.into_iter().any(statics::reads_linked)
        || a.programs().any(|program| {
            (program.targets.iter())
                .any(|target| (target.things.iter()).any(|kind| kind.is.reads_kept_answer()))
                || (program.instructions.iter())
                    .any(|crate::Instruction::Kernel { node, .. }| uses_links(node))
        });
    match links {
        true => refused("linked"),
        false => Ok(()),
    }
}

/// [`activated_apart`] for a mana ability (CR 605.1a). A spend effect's
/// trigger is indexed by a printed face, so it stays with its card.
pub fn mana_apart(a: &crate::ManaAbility) -> Result<(), String> {
    let links = a.production.reads_chosen_color()
        || a.production.counts_chosen()
        || (a.production.conditions())
            .chain(&a.condition)
            .any(statics::reads_linked)
        || a.steps().any(uses_links)
        || (a.spend_restriction.as_ref()).is_some_and(|r| r.reads_choice());
    match (links, &a.spend_restriction) {
        (true, _) => refused("linked"),
        (_, Some(r)) if r.on_spend.is_some() => refused("mana:on_spend"),
        _ => Ok(()),
    }
}

/// CR 607.2a, 613.1f: whether `affects` may be lent the abilities of the
/// public objects named by a static of `card`. Card types alone name the cards, so
/// no reader needs more than their own values.
pub(super) fn lends(affects: &Scope, of: &SetExpr, card: &Definition) -> bool {
    if let SetExpr::Matching {
        zone:
            ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. } | ZoneExpr::Battlefield | ZoneExpr::Exile,
        filter,
    } = of
    {
        return *affects == Scope::Source
            && !reads_tapped(filter)
            && Site::permanents(Moment::Below(Layer::Ability)).counts(of);
    }
    affects.filter().is_none_or(|filter| !reads_tapped(&filter))
        && matches!(of, SetExpr::Past { of: Past::Linked { .. }, filter, .. } if filter
            .0
            .iter()
            .all(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. })))
        // CR 406.3: a card exiled face down has no abilities to give.
        && !card.face_programs().into_iter().any(|program| {
            (program.instructions.iter()).any(|crate::Instruction::Kernel { node, .. }| {
                node.link().is_some() && node.any_verb(&mut |verb| matches!(verb, Verb::Move { to: Destination::Exile { face_down: true, .. }, .. }))
            })
        })
}
