//! The tap keywords a spell has (CR 702.51a convoke, 702.126a improvise):
//! printed, given by a battlefield static as it is now (CR 611.3a), or
//! given by a resolved rule (CR 611.2f). The one reader of every payment,
//! offer and hint.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{HistoryZone, Pred, SpellRuleGift, StaticRule, TapKeyword};
use mtg_view::{TapPay, TapSymbol};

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

/// A spell's cast: who casts it, from where, and the characteristics the
/// grants read (CR 708.4: a face-down spell's are its face-down values).
struct Cast<'a> {
    caster: PlayerId,
    from: Zone,
    characteristics: &'a Characteristics,
    /// A spell on the stack: the `next` rules it spent; before a cast, the
    /// unspent `next` rules it would spend (CR 601.2a, 611.2f).
    spent_by: Option<StackId>,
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
    if txn.is_spell_copy(entry) {
        return Ok(keywords);
    }
    let characteristics = txn.derived_characteristics_with_sources(entry.source_id()?, None)?;
    granted(
        txn,
        &Cast {
            caster: entry.controller,
            from: entry.cast_from,
            characteristics: &characteristics,
            spent_by: Some(entry.id),
        },
        &mut keywords,
    )?;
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
    granted(
        txn,
        &Cast {
            caster: player,
            from: txn.current(card)?.zone,
            characteristics: &definition.characteristics,
            spent_by: None,
        },
        &mut keywords,
    )?;
    Ok(keywords)
}

fn granted(txn: &RulesTxn, cast: &Cast<'_>, keywords: &mut TapKeywords) -> Result<(), String> {
    let from = |zone: Option<HistoryZone>| {
        zone.is_none_or(|zone| history_query::zone_matches(zone, Some(cast.from), cast.caster))
    };
    let filter = |spells: &Pred| spells.matches_characteristics(cast.characteristics) == Some(true);
    for e in &txn.state.rules.effects {
        if let ResolvedEffectKind::SpellRule {
            caster,
            spells,
            from: zone,
            next,
            gives: SpellGift::TapPayment { keyword },
            spent_by,
        } = &e.kind
        {
            let applies = match (*next, cast.spent_by) {
                (true, Some(id)) => *spent_by == Some(id),
                (true, None) => {
                    spent_by.is_none() && *caster == cast.caster && from(*zone) && filter(spells)
                }
                (false, _) => *caster == cast.caster && from(*zone) && filter(spells),
            };
            if applies {
                keywords.add(*keyword);
            }
        }
    }
    for (source, effect) in txn.battlefield_statics(None)? {
        let Some(StaticRule::SpellAbility(grant)) =
            txn.unpack_static_rule(source, effect, |r| matches!(r, StaticRule::SpellAbility(_)))?
        else {
            continue;
        };
        if let SpellRuleGift::TapPayment { keyword } = grant.gives
            && grant.nth.is_none()
            && txn.static_player(&grant.caster, source.controller, cast.caster)
            && from(grant.from)
            && filter(&grant.spells)
        {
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
                        symbol: TapSymbol::Color(c),
                    }),
            );
            pays.push(TapPay {
                via,
                symbol: TapSymbol::Generic,
            });
        }
        if keywords.improvise && characteristics.has_type(CardKind::Artifact) {
            pays.push(TapPay {
                via: mtg_view::TapPayKind::Improvise,
                symbol: TapSymbol::Generic,
            });
        }
        if !pays.is_empty() {
            candidates.push((object.id, pays));
        }
    }
    Ok(candidates)
}
