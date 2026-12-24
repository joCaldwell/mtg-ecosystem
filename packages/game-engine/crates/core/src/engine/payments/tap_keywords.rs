//! The tap keywords a spell has (CR 702.51a convoke, 702.126a improvise,
//! and 702.66a delve, which exiles instead): printed, given by a battlefield static as it is now (CR 611.3a), or
//! given by a resolved rule (CR 611.2f); and the waterbend costs of a spell
//! or an ability (CR 701.67a). The one reader of every payment, offer and
//! hint.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::ActivatedAbility;
use mtg_contracts::kir::{SpellRuleGift, TapKeyword};
use mtg_view::{CostPart, TapPay};
use spell_gifts::SpellCast;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::engine) struct TapKeywords {
    pub convoke: bool,
    pub improvise: bool,
    /// CR 702.66a: cards in the graveyard, exiled rather than tapped.
    pub delve: bool,
    /// CR 701.67b: the generic mana of its waterbend costs, all that a tap
    /// under them can pay.
    pub waterbend: u32,
}

impl TapKeywords {
    fn printed(definition: &Definition) -> Self {
        Self {
            convoke: definition.convoke,
            improvise: definition.improvise,
            delve: definition.delve,
            waterbend: 0,
        }
    }

    fn add(&mut self, keyword: TapKeyword) {
        match keyword {
            TapKeyword::Convoke => self.convoke = true,
            TapKeyword::Improvise => self.improvise = true,
        }
    }

    pub(in crate::engine) fn any(self) -> bool {
        self.convoke || self.improvise || self.delve || self.waterbend > 0
    }

    /// With the most mana the waterbend costs of `definition` can still have
    /// once every option and X is announced.
    fn before_options(self, definition: &Definition) -> Self {
        let most = (definition.cast_options.iter())
            .filter(|option| option.cost().by_tapping())
            .map(|option| match &option.cost().mana {
                Some(mana) if option.cost().xs() == 0 && !option.repeats() => {
                    mana.base.generic.to_u32().unwrap_or(u32::MAX)
                }
                _ => u32::MAX,
            })
            .fold(0, u32::saturating_add);
        Self {
            waterbend: most,
            ..self
        }
    }
}

/// CR 701.67b: the generic mana of the waterbend costs `entry` has announced:
/// what reduces the total lowers that generic mana, never this amount.
fn waterbend_mana(txn: &RulesTxn, entry: &StackInstance) -> Result<u32, String> {
    let x = |count| mtg_contracts::x_part(count, entry.declaration.x.as_ref());
    let mut mana = Quantity::zero();
    if entry.kind.is_spell() {
        let definition = txn.stack_definition(entry)?;
        for option in definition
            .cast_options
            .iter()
            .filter(|o| o.cost().by_tapping())
        {
            if option.required() {
                mana.add(&x(option.cost().xs()));
                mana.add(&option.cost().base_mana().generic);
            }
        }
        for row in entry.declaration.chosen() {
            let option = (row.option.priced(definition)).filter(|o| o.cost().by_tapping());
            if let Some(option) = option {
                let bend = option.cost().base_mana().generic;
                (0..row.times).for_each(|_| mana.add(&bend));
            }
        }
    } else if entry.kind.activated().is_some() {
        let ability = txn.entry_activated(entry)?;
        if ability.cost().by_tapping() {
            mana.add(&x(ability.cost().xs()));
            mana.add(&ability.cost().base_mana().generic);
        }
    }
    Ok(mana.to_u32().unwrap_or(u32::MAX))
}

/// CR 702.51a, 702.126a, 611.2f, 611.3a: the tap keywords of a spell on the
/// stack, or the waterbend cost of an ability there. A spell's are printed,
/// matching battlefield grants as it pays, and the `next` rules it spent as
/// it became cast. A copy is never cast (CR 707.10), so it has only its
/// printed ones.
pub(in crate::engine) fn entry_tap_keywords(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<TapKeywords, String> {
    let waterbend = waterbend_mana(txn, entry)?;
    if !entry.kind.is_spell() {
        return Ok(TapKeywords {
            waterbend,
            ..TapKeywords::default()
        });
    }
    let mut keywords = TapKeywords {
        waterbend,
        ..TapKeywords::printed(txn.stack_definition(entry)?)
    };
    if any_gift(txn)
        && let Some(cast) = SpellCast::of(txn, entry)?
    {
        granted(txn, &cast, &mut keywords)?;
    }
    Ok(keywords)
}

/// [`entry_tap_keywords`] with what `entry` can still announce: the most mana
/// a waterbend cost of it can have.
pub(in crate::engine) fn open_tap_keywords(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<TapKeywords, String> {
    let keywords = entry_tap_keywords(txn, entry)?;
    if entry.kind.is_spell() {
        return Ok(keywords.before_options(txn.stack_definition(entry)?));
    }
    Ok(match entry.kind.activated() {
        Some(_) => activation_tap_keywords(txn.entry_activated(entry)?),
        None => keywords,
    })
}

/// [`open_tap_keywords`] of an ability not yet activated.
pub(in crate::engine) fn activation_tap_keywords(ability: &ActivatedAbility) -> TapKeywords {
    let waterbend = match ability.cost().by_tapping() {
        true if ability.cost().xs() > 0 => u32::MAX,
        true => (ability.cost().base_mana().generic.to_u32()).unwrap_or(u32::MAX),
        false => 0,
    };
    TapKeywords {
        waterbend,
        ..TapKeywords::default()
    }
}

/// [`entry_tap_keywords`] before `card` is cast from where it is: its
/// proposed characteristics, unspent `next` rules and battlefield grants.
pub(in crate::engine) fn proposed_tap_keywords(
    txn: &RulesTxn,
    player: PlayerId,
    card: ObjectId,
    definition: &Definition,
    characteristics: &Characteristics,
) -> Result<TapKeywords, String> {
    let mut keywords = TapKeywords::printed(definition).before_options(definition);
    if any_gift(txn) {
        let cast = SpellCast {
            caster: player,
            from: txn.current(card)?.zone,
            characteristics: std::borrow::Cow::Borrowed(characteristics),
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

/// CR 701.67a, 702.51a, 702.126a: each untapped permanent `controller`
/// controls that may tap for the cost, with every way it pays: a creature under
/// convoke for generic or one of its colours, an artifact under improvise
/// for generic, either under waterbend for generic, and each way that fits
/// when several do, waterbend last. Each is tapped once; only a convoke tap
/// convokes (CR 702.51c). CR 702.66a: under delve also each card in their
/// graveyard, exiled for generic.
pub(in crate::engine) fn tap_candidates_for(
    txn: &RulesTxn,
    controller: PlayerId,
    keywords: TapKeywords,
) -> Result<Vec<(ObjectId, Vec<TapPay>)>, String> {
    if !keywords.any() {
        return Ok(vec![]);
    }
    let mut candidates = vec![];
    if keywords.delve {
        let pay = TapPay {
            via: mtg_view::TapPayKind::Delve,
            symbol: CostPart::Generic,
        };
        let grave = Zone::Graveyard { owner: controller };
        let cards = (txn.state.rules.objects.values()).filter(|object| object.zone == grave);
        candidates.extend(cards.map(|object| (object.id, vec![pay])));
    }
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
        if keywords.waterbend > 0
            && (characteristics.has_type(CardKind::Creature)
                || characteristics.has_type(CardKind::Artifact))
        {
            pays.push(TapPay {
                via: mtg_view::TapPayKind::Waterbend,
                symbol: CostPart::Generic,
            });
        }
        if !pays.is_empty() {
            candidates.push((object.id, pays));
        }
    }
    Ok(candidates)
}
