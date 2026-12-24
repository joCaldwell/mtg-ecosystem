use super::*;
use std::collections::BTreeSet;

/// CR 614.1c, 614.12: a public value chosen by the entering controller.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "choose", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryChoiceSpec {
    /// CR 105.1: one of the five colors other than those in `excluding`
    /// ("choose a color other than green").
    Color {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        excluding: Vec<crate::Color>,
    },
    CreatureType,
    Player {
        opponent: bool,
    },
    /// CR 614.12c, 607.2m: one of the printed anchor words. Each word's
    /// linked triggered abilities (indices into the definition's
    /// `triggered`) exist only while it is the permanent's entry choice.
    Anchor {
        options: Vec<AnchorOption>,
    },
}

/// CR 614.12c: one anchor word and the triggered abilities it marks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnchorOption {
    pub word: String,
    pub triggered: Vec<u32>,
}

impl EntryChoiceSpec {
    /// CR 614.12c: the word whose choice keeps triggered ability `index`,
    /// if an anchor word marks it.
    pub fn linked_word(&self, index: u32) -> Option<&str> {
        let Self::Anchor { options } = self else {
            return None;
        };
        options
            .iter()
            .find(|option| option.triggered.contains(&index))
            .map(|option| option.word.as_str())
    }

    /// Whether the entering controller chooses a color (CR 105.1).
    pub fn is_color(&self) -> bool {
        matches!(self, Self::Color { .. })
    }

    /// Whether `color` is a legal answer to a color choice: one of the five
    /// colors (CR 105.1, colorless is not a color) and not excluded.
    pub fn admits_color(&self, color: crate::Color) -> bool {
        matches!(self, Self::Color { excluding } if color != crate::Color::C && !excluding.contains(&color))
    }
}

/// CR 707.9e, 707.9f, 122.6: counters an entry copy enters with when the
/// copy, read without them, has card type `if_type`. They join the
/// entrant's one placement of each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryCopyCounter {
    pub entry: EntryCounter,
    pub if_type: CardKind,
}

impl EntryCopyCounter {
    /// A fixed positive count of an admitted kind; an additional loyalty
    /// counter joins a planeswalker's printed loyalty (CR 306.5b).
    pub fn valid(&self) -> bool {
        self.entry
            .amount
            .as_fixed()
            .is_some_and(|value| *value >= Quantity::from(1))
            && (self.entry.counter.admitted()
                || (self.entry.counter == CounterKind::Loyalty
                    && self.if_type == CardKind::Planeswalker))
    }
}

/// CR 614.12: entry tap and counter replacements read prospective
/// permanent types, subtypes, identity and control.
pub fn entry_tap_filter(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. }
        | Atom::IsNot {
            object: Ref::Source,
        } => true,
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::ControlledBy { player } => player_is_bound(player),
        Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(entry_tap_filter)
        }
        _ => false,
    })
}

/// CR 306.5b, 614.12: printed loyalty additions are reviewed only for
/// entrants required to be planeswalkers on every branch of the filter.
pub fn entry_counter_kind(kind: &CounterKind, affects: &Scope) -> bool {
    fn planeswalkers(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::Type {
                kind: CardKind::Planeswalker,
            } => true,
            Atom::AnyType { kinds } => kinds.as_slice() == [CardKind::Planeswalker],
            Atom::AnyOf { alternatives } => {
                !alternatives.is_empty() && alternatives.iter().all(planeswalkers)
            }
            _ => false,
        })
    }
    kind.admitted()
        || (*kind == CounterKind::Loyalty
            && matches!(affects, Scope::Matching { filter, .. } if planeswalkers(filter)))
}

/// CR 107.3, 614.12: a defined value reads the common prior battlefield.
/// A multiplier scales a counted amount, never another multiplier. CR 105.1,
/// 400.7d, 903.8: a cast history is the mana or the colours spent on the
/// entrant's own cast, or the controller's commander casts from the command
/// zone; any other history is one read once.
fn entry_amount(amount: &Amount, own: &[crate::CastOption]) -> bool {
    let counted = |a: &Amount| {
        matches!(a, Amount::Count { set: set @ SetExpr::Matching { .. } }
        if cost_amount(a) && !graveyard_other(set))
            || matches!(a, Amount::CostPayments { options } if counts_repeatable(own, options))
            || matches!(a, Amount::History { query }
                if query.cast_number() && query.named_cast().is_none()
                    || query.entry_damage()
                    || cost_amount(a))
    };
    match amount {
        Amount::Fixed { value } => *value > Quantity::zero(),
        Amount::CostPayments { .. } | Amount::Count { .. } | Amount::History { .. } => {
            counted(amount)
        }
        Amount::Times { factor, of } => *factor > Quantity::zero() && counted(of),
        Amount::Greatest { .. } | Amount::Total { .. } => cost_amount(amount),
        _ => false,
    }
}

/// What an entrant can have instead of counters: haste with no end is all
/// that an object keeps of its entry.
fn declined_entry(keywords: &[Keyword]) -> bool {
    matches!(
        keywords,
        [] | [Keyword {
            name: KeywordAbility::Haste,
            ..
        }]
    )
}

/// CR 113.10a, 614.12: a static ability another object can give an entrant
/// before it enters: counters of its own, read without its cast.
pub(in crate::kir) fn granted_entry_supported(ability: &crate::StaticAbility) -> bool {
    let StaticEffect::EntersWithCounters {
        affects: Scope::Source,
        kind,
        amount,
        condition,
        otherwise,
    } = &ability.effect
    else {
        return false;
    };
    let turn = |c: &Cond| {
        c.entry_history_test()
            .is_some_and(|(query, ..)| query.entry_damage())
    };
    let counted = match amount {
        Amount::Fixed { value } => *value > Quantity::zero(),
        Amount::History { query } => query.entry_damage() && condition.is_none(),
        _ => false,
    };
    ability.functioning_zone == crate::FunctioningZone::Battlefield
        && kind.admitted()
        && counted
        && condition.as_ref().is_none_or(turn)
        && otherwise.as_deref().is_none_or(declined_entry)
}

/// CR 400.7, 614.12: an entrant counted from a graveyard is still its
/// former card there, a different object from the prospective permanent, so
/// "other" cannot exclude it. No printed entry count says "other ... card in
/// a graveyard"; such a count is rejected rather than counting the entrant.
fn graveyard_other(set: &SetExpr) -> bool {
    matches!(
        set,
        SetExpr::Matching { zone: ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }, filter }
            if filter.0.iter().any(|atom| matches!(atom, Atom::IsNot { .. }))
    )
}

/// CR 614.12: a battlefield count the pre-entry reader answers before any
/// color-changing effect applies to the entrant.
pub(in crate::kir) fn entry_pred(filter: &Pred) -> bool {
    Site::permanents(Moment::Below(Layer::Color)).answers(filter)
}

pub(super) fn choice_predicate_linked(pred: &Pred, definition: &crate::Definition) -> bool {
    pred.0.iter().all(|atom| {
        let color = match atom {
            Atom::SourceChosenColor {} => true,
            Atom::SourceChosenCreatureType {} => false,
            Atom::AnyOf { alternatives } => {
                return alternatives
                    .iter()
                    .all(|p| choice_predicate_linked(p, definition));
            }
            _ => return true,
        };
        entry_choice(definition, color)
    })
}

/// Whether `definition` chooses a color (`color`) or a creature type as it
/// enters (CR 614.12).
pub(crate) fn entry_choice(definition: &crate::Definition, color: bool) -> bool {
    definition
        .static_abilities
        .iter()
        .any(|ability| match &ability.effect {
            StaticEffect::ChooseOnEntry { choice } => {
                if color {
                    choice.is_color()
                } else {
                    *choice == EntryChoiceSpec::CreatureType
                }
            }
            _ => false,
        })
}

pub(super) fn validate_entry(
    effect: &StaticEffect,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<(), String> {
    let kind = definition.characteristics.kind;
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    match effect {
        // CR 105.1: an exclusion names distinct colors and leaves one.
        StaticEffect::ChooseOnEntry {
            choice: EntryChoiceSpec::Color { excluding },
        } if !excluding.is_empty()
            && (excluding.contains(&crate::Color::C)
                || excluding.len() >= 5
                || excluding.iter().collect::<BTreeSet<_>>().len() != excluding.len()) =>
        {
            invalid("entry-choice:excluding")
        }
        // CR 614.12c: two distinct words, each marking triggered
        // abilities of this definition that no other word marks.
        StaticEffect::ChooseOnEntry {
            choice: EntryChoiceSpec::Anchor { options },
        } if !on_battlefield
            || options.len() != 2
            || options[0].word == options[1].word
            || options.iter().any(|o| {
                o.word.trim().is_empty()
                    || o.triggered.is_empty()
                    || o.triggered
                        .iter()
                        .any(|&i| i as usize >= definition.triggered.len())
            })
            || options[0]
                .triggered
                .iter()
                .any(|i| options[1].triggered.contains(i)) =>
        {
            invalid("entry-choice:anchor")
        }
        StaticEffect::ChooseOnEntry { .. } if on_battlefield => Ok(()),
        StaticEffect::ChooseOnEntry { .. } => invalid("entry-choice"),
        StaticEffect::EnterAsCopy {
            choices,
            exceptions,
            counters,
            ..
        } if on_battlefield
            && declaration_pred_valid(choices)
            && counters.iter().all(EntryCopyCounter::valid) =>
        {
            for exception in exceptions {
                match exception {
                    CopyException::Ability { ability } => match &**ability {
                        GrantedAbility::Mana(_) => return invalid("enter-as-copy:mana"),
                        GrantedAbility::Static(_) => return invalid("enter-as-copy:static"),
                        GrantedAbility::Activated(a)
                            if granted_activated_supported(&Scope::Source, a) => {}
                        GrantedAbility::Triggered(a) if granted_triggered_supported(a) => {}
                        _ => return invalid("enter-as-copy:ability"),
                    },
                    change if change.valid_change() => {}
                    _ => return invalid("enter-as-copy:change"),
                }
            }
            Ok(())
        }
        StaticEffect::EnterAsCopy { .. } => invalid("enter-as-copy"),
        StaticEffect::EntersTapped { affects, condition } => match affects {
            Scope::Source if on_battlefield => match condition {
                None => Ok(()),
                Some(condition) if check_cond(CondSite::Entry, condition).is_ok() => Ok(()),
                Some(_) => invalid("conditional-entry-tapped"),
            },
            Scope::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            } if on_battlefield && condition.is_none() && entry_tap_filter(filter) => Ok(()),
            _ => invalid("enters-tapped"),
        },
        // CR 723.3a: only a preparation card enters prepared.
        StaticEffect::EntersDesignated {
            designation: ObjectDesignation::Prepared,
        } if on_battlefield
            && definition.layout == crate::FaceLayout::Preparation
            && definition.back_face.is_some() =>
        {
            Ok(())
        }
        StaticEffect::EntersDesignated { .. } => invalid("enters-designated"),
        StaticEffect::DayOnEntry {} if on_battlefield => Ok(()),
        StaticEffect::DayOnEntry {} => invalid("day-night"),
        StaticEffect::PayLifeOrEnterTapped { amount } => {
            if on_battlefield && kind == CardKind::Land && *amount > Quantity::zero() {
                Ok(())
            } else {
                invalid("entry-life-payment")
            }
        }
        StaticEffect::RevealOrEnterTapped { filter } => {
            if on_battlefield
                && kind == CardKind::Land
                && !filter.0.is_empty()
                && described(&Plain::CARD, filter).is_ok()
            {
                Ok(())
            } else {
                invalid("entry-reveal")
            }
        }
        // CR 702.82a, c: any number of permanents, and counters for each.
        StaticEffect::GiveToEnter {
            cost,
            optional,
            each: Some(each),
        } => {
            let one = crate::ChosenObjectCost {
                count: crate::CostQuantity::fixed(1),
                ..cost.clone()
            };
            if on_battlefield
                && !optional
                && cost.action == crate::ChosenCostAction::Sacrifice
                && matches!(cost.count, crate::CostQuantity::AnyNumber)
                && one.valid()
                && each.counter.admitted()
                && each
                    .amount
                    .as_fixed()
                    .is_some_and(|n| *n > Quantity::zero())
            {
                Ok(())
            } else {
                invalid("entry-gift:each")
            }
        }
        // An optional gift is one object: taken whole or declined.
        StaticEffect::GiveToEnter {
            cost,
            optional,
            each: None,
        } => {
            let action = matches!(
                cost.action,
                crate::ChosenCostAction::Sacrifice | crate::ChosenCostAction::Discard
            );
            if on_battlefield
                && action
                && cost.valid()
                && cost
                    .fixed_count()
                    .is_some_and(|count| count == 1 || count > 1 && !optional)
            {
                Ok(())
            } else {
                invalid("entry-gift")
            }
        }
        StaticEffect::EntersWithAnnouncedXCounters { kind } => {
            if on_battlefield && kind.admitted() {
                Ok(())
            } else {
                invalid("entry-counters:announced-x")
            }
        }
        StaticEffect::EntersWithCounters {
            affects,
            kind,
            amount,
            condition,
            otherwise,
        } => {
            let fixed = matches!(amount, Amount::Fixed { .. });
            let scope = match affects {
                Scope::Source => condition.as_ref().is_none_or(|c| {
                    fixed
                        && c.entry_history_test().is_some_and(|(query, ..)| {
                            query
                                .paid_options()
                                .is_none_or(|paid| definition.declares_paid(paid))
                        })
                }),
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                } => {
                    // CR 400.7d, 614.12: what the entrant's own cast recorded.
                    let of_cast = matches!(amount, Amount::History { query }
                        if query.cast_number() && query.named_cast().is_none());
                    (fixed || of_cast)
                        && condition.is_none()
                        && otherwise.is_none()
                        && entry_tap_filter(filter)
                }
                _ => false,
            };
            if on_battlefield
                && scope
                && otherwise.as_deref().is_none_or(declined_entry)
                && entry_counter_kind(kind, affects)
                && entry_amount(amount, &definition.cast_options)
            {
                Ok(())
            } else {
                invalid("entry-counters")
            }
        }
        _ => unreachable!("non-entry effect passed to validate_entry"),
    }
}
