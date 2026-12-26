//! Entry-copy static abilities and copy exceptions (CR 707.5, 707.9).
use super::*;

/// CR 707.5, 614.1c: "you may have this enter as a copy of [a permanent]",
/// with its exceptions (CR 707.9, [`copy_changes`]) modifying the copied
/// values; entering tapped, the entry counters and an end-of-turn duration
/// ride on the entry.
pub(super) fn entry_copy(x: &ast::StaticEffectEntryCopy) -> Result<StaticEffect, Failure> {
    let ast::StaticEffectEntryCopy {
        what,
        model,
        optional,
        changes,
        entry,
        entry_exceptions,
        duration,
    } = x;
    if !crate::references::names_source(what) {
        return Err(gap("entry-copy:source"));
    }
    let ast::StaticEffectEntryCopyModel::Choose(choose) = &**model else {
        return Err(gap("entry-copy:reference"));
    };
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    if !you(&choose.who) || optional.as_ref().is_some_and(|o| !you(&o.who)) {
        return Err(gap("entry-copy:who"));
    }
    // CR 707.5: the choice is among permanents or cards, as the AST's zone says.
    let choices = match crate::operands::target_zone(&choose.filter) {
        Some(zone) if zone.zone != ast::Zone::Battlefield => SetExpr::Matching {
            zone: graveyard_zone(zone)?,
            filter: Printed::rule().describe(&choose.filter, Thing::Card(Some(zone)))?,
        },
        _ => SetExpr::battlefield(Printed::rule().describe(&choose.filter, Thing::Permanent)?),
    };
    let duration = match duration.as_deref() {
        None => None,
        Some(ast::Duration::EndOfTurn(_)) => Some(mtg_contracts::Duration::UntilEndOfTurn),
        Some(_) => return Err(gap("entry-copy:duration")),
    };
    Ok(StaticEffect::EnterAsCopy {
        choices,
        optional: optional.is_some(),
        exceptions: copy_changes(changes.iter().flatten(), &|code| {
            gap(&format!("entry-copy:{code}"))
        })?,
        counters: entry_exceptions
            .iter()
            .flatten()
            .map(|item| copy_entry_counter(item, &mut entry_count))
            .collect::<Result<_, _>>()?,
        tapped: entry.is_some(),
        duration,
    })
}

/// CR 707.9a-d: what the exceptions of any copy effect change, in the order
/// they apply: the name, the type line as an effect that changes types does,
/// colors, no mana cost, a constant base power and toughness, then what it
/// has: keywords, abilities, and "this ability".
pub(crate) fn copy_changes<'a>(
    printed: impl IntoIterator<Item = &'a ast::CopyCharacteristicChange>,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<Vec<kir::CopyChange>, Failure> {
    use ast::CopyCharacteristicChange as Printed;
    use kir::{Change, CopyChange};
    let mut out = vec![];
    for change in printed {
        match change {
            Printed::Name(change) => out.push(CopyChange::from(Change::Name {
                name: match change.name.as_str() {
                    "~" => crate::compose::face_name(),
                    name => name.to_owned(),
                },
            })),
            Printed::Types(change) => out.extend(
                crate::rules::type_changes::lower(&change.types, refuse, false, &mut |_| None)?
                    .into_iter()
                    .map(CopyChange::from),
            ),
            Printed::Colors(change) => out.push(CopyChange::from(Change::Colors {
                op: crate::rules::verbs::change_op(change.operation),
                colors: kir::ColorsValue::Listed {
                    colors: change.colors.iter().map(crate::operands::color).collect(),
                },
            })),
            Printed::PowerToughness(change) => {
                let constant = |stat: &ast::Amount| match stat {
                    ast::Amount::Fixed(n) if n.value >= 0 => Ok(Quantity::from(n.value)),
                    _ => Err(refuse("power-toughness")),
                };
                out.push(CopyChange::base(
                    constant(&change.power)?,
                    constant(&change.toughness)?,
                ));
            }
            Printed::Abilities(change) => {
                for gain in &change.abilities {
                    copied_ability(gain, refuse, &mut out)?;
                }
            }
        }
    }
    if let Some(change) = (out.iter().filter_map(CopyChange::change)).find(
        |change| matches!(change, Change::Subtypes { subtypes, .. } if subtypes.listed().is_none()),
    ) {
        return Err(refuse(&variant(change)));
    }
    out.sort_by_key(rank);
    Ok(out)
}

/// CR 707.9a: what `gain` adds to a copy: a keyword and the abilities that
/// come with it, a quoted ability, or the ability that makes the copy.
fn copied_ability(
    gain: &ast::GainedAbility,
    refuse: &dyn Fn(&str) -> Failure,
    out: &mut Vec<kir::CopyChange>,
) -> Result<(), Failure> {
    use kir::{Change, CopyChange};
    let written = |ability, text: Option<String>| {
        Ok(CopyChange::Ability {
            ability: Box::new(ability),
            text: text.ok_or_else(|| refuse("ability:unlocated"))?,
        })
    };
    match gain {
        ast::GainedAbility::ThisAbility(_) => out.push(CopyChange::ThisAbility {}),
        ast::GainedAbility::Quoted(quote) => {
            let ability = match crate::compose::resolving_quoted(&quote.ability)? {
                QuotedAbility::Activated(a) => GrantedAbility::Activated(a),
                QuotedAbility::Triggered(a) => GrantedAbility::Triggered(a),
                QuotedAbility::Mana(_) => return Err(refuse("ability:mana")),
                QuotedAbility::Static(_) => return Err(refuse("ability:static")),
            };
            out.push(written(
                ability,
                crate::compose::quote_text(&quote.ability),
            )?);
        }
        gain => {
            let (keywords, abilities) = crate::rules::gained_keyword(gain, 0)
                .and_then(crate::compose::keywords::Recipe::given)
                .map_err(|_| refuse("ability"))?;
            let line = || match gain {
                ast::GainedAbility::Keyword(gain) => crate::compose::keyword_line(&gain.keyword),
                _ => None,
            };
            if keywords
                .iter()
                .any(|k| k.name == KeywordAbility::Changeling)
            {
                out.push(CopyChange::from(Change::AllCreatureTypes));
            }
            if !keywords.is_empty() {
                out.push(CopyChange::from(Change::AddKeywords { keywords }));
            }
            for ability in abilities {
                out.push(written(ability, line())?);
            }
        }
    }
    Ok(())
}

/// Where a change comes in [`copy_changes`]' order.
fn rank(change: &kir::CopyChange) -> u8 {
    use kir::{Change, CopyChange};
    match change {
        CopyChange::Fixed { change } => match change {
            Change::Name { .. } => 0,
            Change::AddTypes { .. } | Change::SetCardTypes { .. } => 1,
            Change::Colors { .. } => 3,
            Change::SetPowerToughness { .. } => 5,
            Change::AddKeywords { .. } => 6,
            _ => 2,
        },
        CopyChange::NoManaCost {} => 4,
        CopyChange::Ability { .. } => 7,
        CopyChange::ThisAbility {} => 8,
    }
}

/// CR 107.3m, 122.6: a fixed number of counters, or the X of the spell that
/// becomes this permanent.
fn entry_count(count: &ast::Amount) -> Result<kir::Amount, Failure> {
    match count {
        ast::Amount::X(_) => Ok(kir::Amount::announced_x()),
        count => crate::operands::fixed_count(count)
            .filter(|count| *count > 0)
            .map(|count| kir::Amount::fixed(i64::from(count)))
            .ok_or_else(|| gap("entry-copy:counter-count")),
    }
}

/// CR 707.9e, 707.9f, 122.6: "it enters with N additional [kind] counters
/// on it", for some copies only "if it's a [type]".
pub(crate) fn copy_entry_counter(
    item: &ast::CopyEntryCounters,
    amount: &mut dyn FnMut(&ast::Amount) -> Result<kir::Amount, Failure>,
) -> Result<kir::EntryCounter, Failure> {
    use ast::CopyEntryCountersEntrantType as Entrant;
    let only = item.entrant_type.map(|entrant| {
        Pred(vec![kir::Atom::Type {
            kind: match entrant {
                Entrant::Creature => CardKind::Creature,
                Entrant::Planeswalker => CardKind::Planeswalker,
            },
        }])
    });
    Ok(kir::EntryCounter {
        counter: crate::operands::object_counter_kind(&item.counter.r#type)?,
        amount: amount(&item.count)?,
        only,
    })
}
