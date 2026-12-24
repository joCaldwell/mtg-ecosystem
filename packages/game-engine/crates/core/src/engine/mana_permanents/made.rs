//! CR 106.1, 106.7, 608.2h: the mana one instruction adds, read from the game
//! as it is applied. Resolution, what a payment offers, what a land could
//! produce and the most a payment could make all ask it here.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::ObjectFacts;
use crate::query::mana_made::{ManaMade, Units};
use mtg_contracts::ManaColors;
use mtg_contracts::kir::{Past, StepRole};

/// The types each land on the battlefield could produce (CR 106.7).
type CouldProduce = BTreeMap<ObjectId, BTreeSet<Color>>;

/// Who adds the mana of which source, and what the ability's cost and event
/// say about it.
#[derive(Clone, Copy)]
pub(in crate::engine) struct ManaReader<'a> {
    pub player: PlayerId,
    pub source: Option<ObjectId>,
    /// The source as it last was, for one that has left (CR 113.7a, 608.2h).
    pub last: Option<&'a ObjectBefore>,
    /// The counters the cost removed; none before the cost is paid.
    pub removed: Option<&'a Quantity>,
    /// The types the production that triggered this one added (CR 106.12a).
    pub produced: &'a [Color],
    pub(super) lands: Option<&'a CouldProduce>,
}

impl<'a> ManaReader<'a> {
    /// An ability of `source` whose costs aren't paid.
    pub(in crate::engine) fn of(player: PlayerId, source: Option<ObjectId>) -> Self {
        Self {
            player,
            source,
            last: None,
            removed: None,
            produced: &[],
            lands: None,
        }
    }

    pub(super) fn paid(a: &'a ManaActivation) -> Result<Self, String> {
        let receipt = a.paid.as_deref().ok_or("unpaid mana ability")?;
        Ok(Self {
            last: Some(&receipt.source),
            removed: receipt.counter_removal.as_ref().map(|paid| &paid.count),
            ..Self::of(a.player, Some(a.source))
        })
    }
}

impl RulesTxn {
    /// CR 614.15: the branch of `production` that applies now.
    #[inline]
    pub(in crate::engine) fn active_mana_production<'p>(
        &self,
        reader: ManaReader<'_>,
        production: &'p ManaProduction,
    ) -> Result<&'p ManaProduction, String> {
        active_mana_production(self, reader, production)
    }

    #[inline]
    pub(in crate::engine) fn mana_made(
        &self,
        reader: ManaReader<'_>,
        production: &ManaProduction,
    ) -> Result<ManaMade, String> {
        mana_made(self, reader, production)
    }

    #[inline]
    pub(in crate::engine) fn mana_amount(
        &self,
        reader: ManaReader<'_>,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        read_amount(self, reader, amount)
    }

    /// CR 106.7: every type `production` could add now, whatever its costs.
    #[inline]
    pub fn mana_colors(
        &self,
        player: PlayerId,
        production: &ManaProduction,
        source: Option<ObjectId>,
    ) -> Result<Vec<Color>, String> {
        let one = Quantity::from(1);
        let reader = ManaReader {
            removed: Some(&one),
            ..ManaReader::of(player, source)
        };
        Ok(mana_made(self, reader, production)?.colors())
    }

    /// What the seat that activated `a` is asked about its mana.
    #[inline]
    pub(super) fn activation_question(&self, a: &ManaActivation) -> Result<ManaQuestion, String> {
        self.mana_made(ManaReader::paid(a)?, &a.ability.production)?
            .question()
    }

    /// The decision that asks `question`; none when it asks nothing.
    #[inline]
    pub(in crate::engine) fn mana_question(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        amount: Option<Quantity>,
        question: &ManaQuestion,
    ) -> Option<Decision<Rules>> {
        mana_question(self, player, source, amount, question)
    }
}

fn active_mana_production<'p>(
    txn: &RulesTxn,
    reader: ManaReader<'_>,
    mut production: &'p ManaProduction,
) -> Result<&'p ManaProduction, String> {
    while let Some(instead) = &production.instead {
        let ctx = context(reader);
        if !txn.evaluate_condition(&ctx, &instead.condition)? {
            break;
        }
        production = &instead.production;
    }
    Ok(production)
}

fn context(reader: ManaReader<'_>) -> CondCtx<'static> {
    CondCtx::Activation {
        player: reader.player,
        source: reader.source,
        spell: None,
    }
}

fn mana_made(
    txn: &RulesTxn,
    reader: ManaReader<'_>,
    production: &ManaProduction,
) -> Result<ManaMade, String> {
    let branch = active_mana_production(txn, reader, production)?;
    ManaMade::read(
        branch,
        |colors| read_colors(txn, reader, colors),
        |amount| read_amount(txn, reader, amount),
    )
}

fn read_colors(
    txn: &RulesTxn,
    reader: ManaReader<'_>,
    colors: &ManaColors,
) -> Result<Vec<Color>, String> {
    Ok(match colors {
        ManaColors::Listed { colors } => colors.clone(),
        ManaColors::SourceChosen {} => return Err("unbound mana production".into()),
        // CR 702.124c, 903.4: both designations contribute their original
        // color identities, independently of zone or control.
        ManaColors::Commander {} => crate::query::commander_colors(
            txn.state.rules.commanders.records.values(),
            reader.player,
        )
        .unwrap_or_default()
        .into_iter()
        .collect(),
        ManaColors::Produced {} => {
            if reader.produced.is_empty() {
                return Err("unbound event mana production".into());
            }
            reader.produced.to_vec()
        }
        ManaColors::CouldProduce { lands, colors_only } => {
            let read;
            let table = match reader.lands {
                Some(table) => table,
                None => {
                    read = could_produce(txn)?;
                    &read
                }
            };
            let mut types = BTreeSet::new();
            for land in txn.condition_members(&context(reader), lands)? {
                types.extend(table.get(&land).into_iter().flatten().copied());
            }
            if *colors_only {
                types.remove(&Color::C);
            }
            types.into_iter().collect()
        }
        ManaColors::Among { set } => {
            let mut colors = BTreeSet::new();
            for object in txn.condition_members(&context(reader), set)? {
                let facts = txn.object_facts(txn.current(object)?);
                let read = facts.derived().ok_or("unreadable mana colors")?;
                colors.extend(read.colors.iter().copied());
            }
            colors.remove(&Color::C);
            colors.into_iter().collect()
        }
    })
}

/// CR 608.2h: a number the game supplies as the mana is added. What it reads
/// of its source is the source as it is, or as it last was.
fn read_amount(
    txn: &RulesTxn,
    reader: ManaReader<'_>,
    amount: &Amount,
) -> Result<Quantity, String> {
    let source = || {
        let source = reader.source.ok_or("this mana reads no source")?;
        let here = (txn.current(source)).is_ok_and(Object::present_on_battlefield);
        if here {
            return txn.object_before(source);
        }
        (last_known::departed(txn, source).or(reader.last))
            .cloned()
            .ok_or_else(|| "the mana's source is unknown".into())
    };
    Ok(match amount {
        Amount::Fixed { value } => value.clone(),
        Amount::Times { factor, of } => {
            let mut amount = read_amount(txn, reader, of)?;
            amount.multiply(factor);
            amount
        }
        Amount::Sum { terms } => {
            let mut sum = Quantity::zero();
            for term in terms {
                sum.add(&read_amount(txn, reader, term)?);
            }
            sum
        }
        Amount::Var {
            of:
                Ref::Past {
                    of: Past::Cost,
                    role: StepRole::Amount,
                    ..
                },
        } => (reader.removed.cloned()).ok_or("missing settled mana counter removal")?,
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => source()?.counter_balance(counter.as_ref()),
        Amount::StatOf {
            object: Ref::Source,
            stat,
        }
        | Amount::SignedStatOf {
            object: Ref::Source,
            stat,
        } => txn.stat_of(&source()?, *stat),
        Amount::Devotion { colors, .. } => txn.devotion(reader.player, colors)?,
        // CR 607.2d: the type the source chose as it entered.
        Amount::Count {
            set: SetExpr::Matching { zone, filter },
        } if filter.reads_source_type() => {
            let entry = source()?.entry_selection;
            let chosen = entry.as_ref().and_then(EntrySelection::event_choice);
            let amount = Amount::Count {
                set: SetExpr::Matching {
                    zone: zone.clone(),
                    filter: filter.with_source_choice(chosen.as_ref()),
                },
            };
            read_amount(txn, reader, &amount)?
        }
        amount => txn
            .condition_amount(&context(reader), amount)?
            .unwrap_or_default(),
    })
}

/// CR 106.7: the smallest answer when lands ask about each other. An
/// ability's own costs and limits don't matter.
fn could_produce(txn: &RulesTxn) -> Result<CouldProduce, String> {
    let one = Quantity::from(1);
    let mut table = CouldProduce::new();
    let mut readers = vec![];
    for card in txn.state.rules.battlefield_cards() {
        let Some(land) = txn.state.rules.objects.get(card) else {
            continue;
        };
        if !land.present_on_battlefield() || !txn.characteristics(land.id)?.has_type(CardKind::Land)
        {
            continue;
        }
        let mut types: BTreeSet<Color> = txn.intrinsic_mana_colors(land.id)?.into_iter().collect();
        for (_, ability) in txn.current_mana_abilities(land.id)? {
            if ability.production.reads_lands() {
                readers.push((land.id, land.controller, ability.production));
            } else {
                types.extend(txn.mana_colors(
                    land.controller,
                    &ability.production,
                    Some(land.id),
                )?);
            }
        }
        table.insert(land.id, types);
    }
    loop {
        let mut changed = false;
        for (land, controller, production) in &readers {
            let reader = ManaReader {
                removed: Some(&one),
                lands: Some(&table),
                ..ManaReader::of(*controller, Some(*land))
            };
            let made = mana_made(txn, reader, production)?.colors();
            let types = table.get_mut(land).ok_or("missing could-produce land")?;
            let before = types.len();
            types.extend(made);
            changed |= types.len() != before;
        }
        if !changed {
            return Ok(table);
        }
    }
}

fn mana_question(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    amount: Option<Quantity>,
    question: &ManaQuestion,
) -> Option<Decision<Rules>> {
    let reason = Reason::ManaColor { source, amount };
    let candidates = match question {
        ManaQuestion::Nothing { .. } => return None,
        ManaQuestion::Split { colors, total } => {
            return Some(txn.mana_split(player, reason, colors.clone(), total.clone()));
        }
        ManaQuestion::Color { choices } => (choices.iter())
            .map(|(color, _)| Candidate::Color { color: *color })
            .collect(),
        ManaQuestion::Bundle { bundles } => (bundles.iter())
            .map(|symbols| Candidate::ManaBundle {
                symbols: symbols.clone(),
            })
            .collect(),
    };
    Some(txn.pick(player, reason, candidates, 1, 1))
}

/// The mana `input` answers `question` with.
pub(in crate::engine) fn answered(
    question: &ManaQuestion,
    input: &PendingInput,
) -> Result<Units, String> {
    let foreign = "mana answer was not offered";
    if let ManaQuestion::Split { colors, total } = question {
        let mut units = vec![];
        let mut sum = Quantity::zero();
        for (candidate, share) in input.allocations()? {
            if share.is_negative() {
                return Err("negative mana share".into());
            }
            sum.add(&share);
            if share > Quantity::zero() {
                match candidate {
                    Candidate::Color { color } if colors.contains(color) => {
                        units.push((*color, share));
                    }
                    _ => return Err(foreign.into()),
                }
            }
        }
        return if sum == *total {
            Ok(units)
        } else {
            Err("mana split does not cover its amount".into())
        };
    }
    let named = match input.one()? {
        Candidate::Color { color } => question.of_color(*color),
        Candidate::ManaBundle { symbols } => question.named(symbols),
        _ => None,
    };
    named.ok_or_else(|| foreign.into())
}
