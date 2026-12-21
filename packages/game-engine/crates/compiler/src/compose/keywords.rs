//! Keyword table for complete printed keyword rules.
//!
//! CR 702 (pinned 2026-11-06). Entwine and escalate add checked cost terms for
//! the chosen modes. Overload switches one simple battlefield target to
//! a matching set. Affinity and escape share their existing lowerers'
//! printed operand proof. Devoid's all-zone color is part of the copiable
//! characteristics.
//! Spectacle (702.137) offers fixed alternative mana after an opponent's
//! settled life loss this turn. Extort (702.101) offers one hybrid mana
//! payment and links life gain to the resulting actual loss.
//!
//! Located gaps:
//! - Bestow (702.103) needs alternative stack characteristics, Aura entry
//!   and the fallback to the creature when attachment becomes illegal.
//! - Storm (702.40) with multiple or other target domains needs more
//!   retargeting shapes. Alternate and modal forms need frozen selections.
//! - Offspring (702.175) needs a copy with a power and toughness exception.
//! - Replicate (702.56) needs a cast trigger that expands a count of linked
//!   payments into spell copies with independent optional retargeting.
//! - Splice (702.47) needs a private hand reveal during announcement and
//!   rules-text composition before targets and the cost lock.
//! - Nonmana flashback beyond fixed life payment or sacrificing a fixed
//!   number of creatures or lands of one basic land type needs a broader
//!   graveyard-cast payment contract.
//! - Enchant player (702.5d) needs an attachment host that can retain a
//!   player through entry, state-based actions and multiplayer departure.
//! - Unproved enchant qualities need proof of the same predicate in the
//!   Aura's announcement target, entry attachment and state-based checks.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

mod activated;
mod affinity;
mod cast_costs;
mod catalog;
mod enchant;
mod printed;
mod protection;
mod triggered_cast;
mod triggered_combat;
mod triggered_death;
mod triggered_entry;
mod ward_grants;

pub(super) use activated::{
    counter_activation, crew, cycling, encore, equip, graveyard_copy, graveyard_copy_kind,
    ninjutsu, typecycling, unearth,
};
use activated::{equip_ability, equip_filter, equip_spelling};
use affinity::only;
pub(super) use affinity::{affinity, affinity_atoms, undaunted};
pub(super) use cast_costs::{
    alternative_mana, buyback, dash, escape, evoke, face_down, flashback, foretell, keyword_mana,
    linked_cost, madness, miracle, mode_cost, mode_cost_instance, overload, suspend,
};
use cast_costs::{printed_mana, single_mana};
use catalog::{LANDWALK, TABLE, TRIGGERED, amount};
pub(super) use catalog::{
    admit, deck_construction, deck_construction_line, is_triggered, lower, missing_machinery,
    proves_complex_keyword, unproved_form,
};
pub(crate) use catalog::{bare, basic_landwalk, landwalk, parameters};
use enchant::enchant_restriction;
pub(super) use enchant::{enchant, enchant_form};
pub(super) use printed::{
    LineToken, lex_line, printed, printed_with_grants, triggered_instances_printed,
    triggered_printed,
};
pub(crate) use protection::protection;
pub(crate) use triggered_cast::cast_keyword_trigger;
use triggered_cast::lower_cast_trigger;
use triggered_combat::lower_combat_trigger;
pub(super) use triggered_death::echo;
use triggered_death::lower_death_trigger;
use triggered_entry::lower_entry_trigger;
pub(super) use triggered_entry::{
    exiles_linked, partner_with, squad, token_equipment, triggered_static,
};
pub(crate) use ward_grants::Holder;
pub(super) use ward_grants::{granted, ward, ward_printed};

fn target(domain: TargetDomain, filter: Option<PermanentFilter>) -> TargetSpec {
    TargetSpec {
        slot: 0,
        selection_id: "attachment-host".into(),
        chooser: Chooser::Controller,
        stage: EvaluationStage::Announcement,
        domain,
        announcement: Default::default(),
        filter,
    }
}

fn trigger_on(pattern: EventPattern, program: SpellProgram) -> TriggeredAbility {
    trigger_on_if(pattern, None, program)
}

/// [`trigger_on`] with an intervening "if" (CR 603.4).
fn trigger_on_if(
    pattern: EventPattern,
    intervening: Option<kir::Cond>,
    program: SpellProgram,
) -> TriggeredAbility {
    TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: if pattern.casts_source() {
            FunctioningZone::Stack
        } else {
            FunctioningZone::Battlefield
        },
        condition: TriggerCondition::on_if(pattern, intervening),
        program,
    }
}

/// CR 707.2: copies of the source for the resolving ability’s controller.
fn source_copy(
    context: Context,
    count: Amount,
    tapped: bool,
    attacking: Option<kir::AttackEntry>,
    exceptions: Vec<kir::CopyException>,
) -> kir::Node {
    kir::Node::Do(Verb::CreateTokens {
        controller: PlayerExpr::you(context),
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Copy {
                original: Ref::Source,
                exceptions,
            },
        }],
        tapped,
        attacking,
    })
}

/// CR 603.7c: capture all the tokens actually made by the first instruction.
fn delayed_created(block: u32, step: BeginningStep, verb: Verb) -> Instruction {
    kernel(
        kir::Node::Delayed {
            event: kir::DelayedEvent::step(step, PlayerExpr::EachPlayer, false),
            capture_from: Some(0),
            capture_event_object: None,
            capture_target: None,
            program: Box::new(
                SpellProgram::instructions(SpellTiming::Instant)
                    .with_instructions([Instruction::act(verb, block)]),
            ),
        },
        block,
    )
}

/// One kernel step of a triggered program, labelled with its printed block.
fn kernel(node: kir::Node, block: u32) -> Instruction {
    Instruction::Kernel {
        source_block: block,
        node,
    }
}

/// "[What] gets +P/+T until end of turn" (CR 611.2a, 613.4c).
fn pump(what: kir::SetExpr, power: u32, toughness: u32) -> kir::Node {
    kir::Node::Do(kir::Verb::Continuous {
        what,
        changes: vec![kir::Change::PowerToughness {
            power: kir::Amount::fixed(i64::from(power)),
            toughness: kir::Amount::fixed(i64::from(toughness)),
        }],
        until: kir::Until::EndOfTurn,
    })
}

/// CR 608.2h, 611.2c: "[what] gets +X/+X until end of turn", X counted once.
fn counted_pump(what: kir::SetExpr, amount: kir::Amount) -> kir::Node {
    kir::Node::Do(kir::Verb::Continuous {
        what,
        changes: vec![kir::Change::PowerToughness {
            power: amount.clone(),
            toughness: amount,
        }],
        until: kir::Until::EndOfTurn,
    })
}

/// "N for each [counted thing]" (CR 608.2h).
fn times(n: u32, of: kir::Amount) -> kir::Amount {
    if n == 1 {
        of
    } else {
        kir::Amount::Times {
            factor: Quantity::from(i64::from(n)),
            of: Box::new(of),
        }
    }
}

/// The complete defining trigger of one printed triggered keyword.
/// "This creature" forms apply to creature cards only; "this permanent"
/// forms to permanent cards. Pinned rules text:
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn triggered(
    holder: Holder,
    keyword: &ast::KeywordInstance,
    block: u32,
) -> Result<TriggeredAbility, Failure> {
    let n = amount(keyword).unwrap_or(1);
    if let Some(ability) = lower_cast_trigger(holder, keyword, block) {
        return Ok(ability);
    }
    if let Some(ability) = lower_combat_trigger(holder, keyword, n, block) {
        return Ok(ability);
    }
    if let Some(ability) = lower_entry_trigger(holder, keyword, n, block)? {
        return Ok(ability);
    }
    if let Some(ability) = lower_death_trigger(holder, keyword, n, block)? {
        return Ok(ability);
    }
    Err(unsupported(
        "keyword",
        format!("keyword:{}:source", keyword.keyword),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw(kind: &str, flt: &str) -> ast::KeywordInstance {
        ast::decode_keyword_instance_str(&format!(r#"{{"keyword":"{kind}","filter":{flt}}}"#))
            .unwrap()
    }

    #[test]
    fn enchant_and_affinity_parameters_and_rejections() {
        for (line, flt, types) in [
            (
                "Enchant creature",
                r#"{"types":["creature"]}"#,
                vec![CardKind::Creature],
            ),
            (
                "Enchant artifact",
                r#"{"types":["artifact"]}"#,
                vec![CardKind::Artifact],
            ),
            (
                "Enchant land",
                r#"{"types":["land"]}"#,
                vec![CardKind::Land],
            ),
            ("Enchant permanent", r#"{"cls":"permanent"}"#, vec![]),
        ] {
            let k = kw("enchant", flt);
            let spec = enchant(&k, line).unwrap();
            assert!(
                spec.domain == TargetDomain::BattlefieldPermanent
                    && spec.filter.map(|f| f.types) == Some(types)
            );
            assert!(enchant(&k, "Enchant player").is_err());
        }
        for row in [
            r#"Enchant creature you control|{"types":["creature"],"control":"you"}"#,
            r#"Enchant artifact an opponent controls|{"types":["artifact"],"control":"opponent"}"#,
            r#"Enchant basic land you control|{"types":["land"],"supertypes":["basic"],"control":"you"}"#,
            r#"Enchant nonbasic land|{"types":["land"],"nonSupertypes":["basic"]}"#,
            r#"Enchant legendary creature|{"types":["creature"],"supertypes":["legendary"]}"#,
            r#"Enchant nonland permanent|{"cls":"permanent","nonTypes":["land"]}"#,
            r#"Enchant nonblack creature|{"types":["creature"],"nonColors":["black"]}"#,
            r#"Enchant green creature|{"types":["creature"],"colors":["green"]}"#,
            r#"Enchant non-Wall creature|{"types":["creature"],"nonSubtypes":["Wall"]}"#,
            r#"Enchant artifact creature|{"types":["artifact","creature"]}"#,
            r#"Enchant Giant you control|{"subtypes":["Giant"],"control":"you"}"#,
            r#"Enchant creature, planeswalker, or Clue|{"allOf":[{"anyOf":[{"types":["creature"]},{"types":["planeswalker"]},{"subtypes":["Clue"]}]}]}"#,
            r#"Enchant red or green creature|{"types":["creature"],"allOf":[{"anyOf":[{"colors":["red"]},{"colors":["green"]}]}]}"#,
        ] {
            let (line, flt) = row.split_once('|').unwrap();
            let k = kw("enchant", flt);
            assert!(enchant(&k, line).unwrap().filter.is_some());
            assert!(enchant_form(&k).as_deref() == Some(format!("e{}", &line[1..]).as_str()));
            assert!(enchant(&k, "Enchant creature").unwrap_err().unsupported);
        }
        for row in [
            r#"Enchant tapped creature|{"types":["creature"],"status":["tapped"]}|keyword:enchant:filter:status"#,
            r#"Enchant creature without flying|{"types":["creature"],"withoutAbility":["flying"]}|keyword:enchant:filter:without_ability"#,
            r#"Enchant creature card in a graveyard|{"cls":"card","types":["creature"]}|keyword:enchant:filter:cls"#,
            r#"Enchant snow land you control|{"types":["land"],"supertypes":["snow"],"control":"you"}|keyword:enchant:filter"#,
            r#"Enchant creature you don't control|{"types":["creature"],"control":"not-you"}|keyword:enchant:printed"#,
            r#"Enchant creature|{"types":["creature"],"control":"you"}|keyword:enchant:printed"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(enchant(&kw("enchant", p[1]), p[0]).unwrap_err().reason == p[2]);
        }
        for row in [
            r#"snow lands|{"supertypes":["snow"],"types":["land"]}"#,
            r#"planeswalkers|{"types":["planeswalker"]}"#,
            r#"Affinity|{"types":["artifact"]}"#,
        ] {
            let (q, flt) = row.split_once('|').unwrap();
            let e = affinity(&kw("affinity", flt), &format!("Affinity for {q}")).unwrap_err();
            assert!(e.unsupported && e.reason == format!("keyword:affinity:parameters:{q}"));
        }
    }
}
