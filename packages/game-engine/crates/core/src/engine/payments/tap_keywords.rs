//! The tap keywords a spell has (CR 702.51a convoke, 702.126a improvise):
//! printed, given by a battlefield static as it is now (CR 611.3a), or
//! given by a resolved rule (CR 611.2f). The one reader of every payment,
//! offer and hint.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{SpellRuleGift, TapKeyword};
use mtg_view::{CostPart, TapPay};
use spell_gifts::SpellCast;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::engine) struct TapKeywords {
    pub convoke: bool,
    pub improvise: bool,
}

impl TapKeywords {
    fn printed(definition: &Definition) -> Self {
        Self {
            convoke: definition.convoke,
            improvise: definition.improvise,
        }
    }

    fn add(&mut self, keyword: TapKeyword) {
        match keyword {
            TapKeyword::Convoke => self.convoke = true,
            TapKeyword::Improvise => self.improvise = true,
        }
    }

    pub(in crate::engine) fn any(self) -> bool {
        self.convoke || self.improvise
    }
}

/// CR 702.51a, 702.126a, 611.2f, 611.3a: the tap keywords of a spell on the
/// stack: printed, matching battlefield grants as it pays, and the `next`
/// rules it spent as it became cast. A copy is never cast (CR 707.10), so
/// it has only its printed ones.
pub(in crate::engine) fn spell_tap_keywords(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<TapKeywords, String> {
    if !entry.kind.is_spell() {
        return Ok(TapKeywords::default());
    }
    let mut keywords = TapKeywords::printed(txn.stack_definition(entry)?);
    if any_gift(txn)
        && let Some(cast) = SpellCast::of(txn, entry)?
    {
        granted(txn, &cast, &mut keywords)?;
    }
    Ok(keywords)
}

/// [`spell_tap_keywords`] before `card` is cast from where it is: its
/// proposed characteristics, unspent `next` rules and battlefield grants.
pub(in crate::engine) fn proposed_tap_keywords(
    txn: &RulesTxn,
    player: PlayerId,
    card: ObjectId,
    definition: &Definition,
) -> Result<TapKeywords, String> {
    let mut keywords = TapKeywords::printed(definition);
    if any_gift(txn) {
        let cast = SpellCast {
            caster: player,
            from: txn.current(card)?.zone,
            characteristics: std::borrow::Cow::Borrowed(&definition.characteristics),
            entry: None,
        };
        granted(txn, &cast, &mut keywords)?;
    }
    Ok(keywords)
}

fn any_gift(txn: &RulesTxn) -> bool {
    let rule = |e: &ResolvedEffect| matches!(e.kind, ResolvedEffectKind::SpellRule { .. });
    spell_gifts::any_static(txn) || txn.state.rules.effects.iter().any(rule)
}

fn granted(txn: &RulesTxn, cast: &SpellCast<'_>, keywords: &mut TapKeywords) -> Result<(), String> {
    for (_, gives) in cast.rules(txn) {
        if let SpellGift::TapPayment { keyword } = gives {
            keywords.add(*keyword);
        }
    }
    let tap = |gift: &SpellRuleGift| matches!(gift, SpellRuleGift::TapPayment { .. });
    for (_, grant) in cast.grants(txn, tap)? {
        if let SpellRuleGift::TapPayment { keyword } = grant.gives {
            keywords.add(keyword);
        }
    }
    Ok(())
}

/// CR 702.51a, 702.126a: each untapped permanent `controller` controls
/// that may tap for the cost, with every way it pays: a creature under
/// convoke for generic or one of its colours, an artifact under improvise
/// for generic, an artifact creature under both each way. Each is tapped
/// once; only a convoke tap convokes (CR 702.51c).
pub(in crate::engine) fn tap_candidates_for(
    txn: &RulesTxn,
    controller: PlayerId,
    keywords: TapKeywords,
) -> Result<Vec<(ObjectId, Vec<TapPay>)>, String> {
    if !keywords.any() {
        return Ok(vec![]);
    }
    let mut candidates = vec![];
    for object in txn.state.rules.objects.values().filter(|object| {
        object.present_on_battlefield() && object.controller == controller && !object.tapped
    }) {
        let characteristics = txn.derived_characteristics_with_sources(object.id, None)?;
        let mut pays = vec![];
        if keywords.convoke && characteristics.has_type(CardKind::Creature) {
            let via = mtg_view::TapPayKind::Convoke;
            pays.extend(
                characteristics
                    .colors
                    .iter()
                    .filter(|&&c| c != Color::C)
                    .map(|&c| TapPay {
                        via,
                        symbol: CostPart::Color(c),
                    }),
            );
            pays.push(TapPay {
                via,
                symbol: CostPart::Generic,
            });
        }
        if keywords.improvise && characteristics.has_type(CardKind::Artifact) {
            pays.push(TapPay {
                via: mtg_view::TapPayKind::Improvise,
                symbol: CostPart::Generic,
            });
        }
        if !pays.is_empty() {
            candidates.push((object.id, pays));
        }
    }
    Ok(candidates)
}
