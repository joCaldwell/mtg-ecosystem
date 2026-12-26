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
//! - Storm (702.40) with multiple or other target domains needs more
//!   retargeting shapes. Alternate and modal forms need frozen selections.
//! - Offspring (702.175) needs a copy with a power and toughness exception.
//! - Replicate (702.56) needs a cast trigger that expands a count of linked
//!   payments into spell copies with independent optional retargeting.
//! - Splice (702.47) needs a private hand reveal during announcement and
//!   rules-text composition before targets and the cost lock.
//! - Nonmana flashback beyond fixed life payment, tapping a fixed number of
//!   permanents, or sacrificing a fixed number of creatures or lands of one
//!   basic land type needs a broader graveyard-cast payment contract.
//! - Enchant player (702.5d) needs an attachment host that can retain a
//!   player through entry, state-based actions and multiplayer departure.
//! - Unproved enchant qualities need proof of the same predicate in the
//!   Aura's announcement target, entry attachment and state-based checks.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

mod activated;
mod affinity;
pub(crate) use affinity::{affinity_count, generic_reduction};
mod cast_costs;
mod catalog;
mod enchant;
mod gift;
mod printed;
mod protection;
mod recipes;
mod triggered_cast;
mod triggered_combat;
mod triggered_death;
mod triggered_entry;
mod ward_grants;

use activated::{
    counter_activation, craft, crew, cycling, encore, equip, graveyard_copy, ninjutsu, reconfigure,
    reinforce, saddle, scavenge, station, transmute, typecycling, unearth,
};
pub(super) use activated::{equip_quality, materials};
use affinity::{affinity, affinity_atoms, only, split_second, undaunted};
pub(super) use cast_costs::{
    alternative_cost, cast_option, discard_to_cast, escape, face_down, flashback, foretell,
    harmonize, keyword_mana, land_mayhem, later_cost, mode_cost, mode_cost_instance,
    numbered_alternative, optional_cost, permanent_cost, plot, suspend,
};
use cast_costs::{casualty, suspended, teamwork};
pub(crate) use cast_costs::{escape_exile, given_option, printed_mana};
use catalog::amount;
pub(crate) use catalog::parameters;
pub(super) use catalog::{
    deck_construction_line, missing_machinery, proves_complex_keyword, unproved_form,
};
use enchant::enchant_restriction;
pub(super) use enchant::{enchant, enchant_form};
pub(super) use gift::{gift, gift_trigger};
use kir::nouns::COUNT_WORDS as NUMBERS;
pub(super) use printed::{Evidence, LineToken, lex_line};
pub(crate) use protection::protection;
use recipes::Piece;
pub(crate) use recipes::{Instance, Recipe, alone, expand, for_face, named};
pub(super) use recipes::{casts, once_each_turn, quality_phrase};
pub(crate) use triggered_cast::cast_keyword_trigger;
pub(super) use triggered_cast::paid_copies;
use triggered_cast::{cast_trigger, own_cast_trigger};
use triggered_combat::combat_trigger;
use triggered_death::{cumulative_upkeep, death_trigger, echo, recover};
pub(crate) use triggered_entry::tribute_choices;
use triggered_entry::{
    amplify, backup, bloodthirst, champion, counters_or, devour, enters_with, entry_trigger,
    fading, is_x, partner_with, read_ahead, sunburst, token_equipment, tribute, umbra_armor,
    vanishing,
};
pub(super) use triggered_entry::{final_chapter, paid_tokens, tribute_paid};
pub(crate) use ward_grants::Holder;
use ward_grants::ward;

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
    exceptions: Vec<kir::CopyChange>,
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
        counters: vec![],
        attached: None,
    })
}

/// CR 603.4: "if its [keyword] cost was paid", of the cast that made the event.
fn was_paid(keyword: CastKeyword) -> kir::Cond {
    turn_facts::own_paid(keyword).compare(kir::Cmp::AtLeast, 1.into())
}

/// How many times a paid cost was paid: one unless it is repeatable.
fn payments(keyword: CastKeyword, cost: &CastOption) -> Amount {
    if cost.repeats() {
        Amount::CostPayments {
            options: cast_options::own(keyword),
        }
    } else {
        Amount::fixed(1)
    }
}

/// CR 603.7c: `verb` reads, as its name 0, all the tokens the creator's step
/// `of` actually made.
fn delayed_created(block: u32, step: BeginningStep, of: u32, verb: Verb) -> Instruction {
    kernel(
        kir::Node::Delayed {
            ability: Box::new(TriggeredAbility::created(
                kir::EventPattern::StepBegins {
                    step,
                    active: PlayerExpr::EachPlayer,
                },
                SpellProgram::instructions(SpellTiming::Instant)
                    .with_instructions([Instruction::act(verb, block)]),
            )),
            waits: kir::Waits::next(),
            take: vec![kir::Take {
                id: 0,
                from: kir::Past::Step { id: of },
                is: kir::Pred::default(),
            }],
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
    kir::Node::Do(kir::Verb::continuous(
        what,
        kir::Until::EndOfTurn,
        vec![kir::Change::PowerToughness {
            power: kir::Amount::fixed(i64::from(power)),
            toughness: kir::Amount::fixed(i64::from(toughness)),
        }],
    ))
}

/// CR 608.2h, 611.2c: "[what] gets +X/+X until end of turn", X counted once.
fn counted_pump(what: kir::SetExpr, amount: kir::Amount) -> kir::Node {
    kir::Node::Do(kir::Verb::continuous(
        what,
        kir::Until::EndOfTurn,
        vec![kir::Change::PowerToughness {
            power: amount.clone(),
            toughness: amount,
        }],
    ))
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
