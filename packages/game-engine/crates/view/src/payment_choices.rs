use crate::{JointRule, PayStep, Shape, Slot, SlotRole, TapPayer, TapPick, TapSymbol};
use mtg_contracts::{Color, ManaCost, Quantity};
use std::collections::{BTreeMap, BTreeSet};

/// Find a legal assignment for mana-payment slots. Each object can cover one
/// slot, even when its colors make it a candidate in several.
pub fn distinct_payment_choices(
    slots: &[Slot],
    minimum: u32,
    desired: u32,
) -> Option<Vec<Vec<u32>>> {
    fn augment(
        index: usize,
        slots: &[Slot],
        owners: &mut BTreeMap<u32, usize>,
        seen: &mut BTreeSet<usize>,
    ) -> bool {
        seen.insert(index)
            && slots[index].allowed.iter().any(|&candidate| {
                if owners
                    .get(&candidate)
                    .copied()
                    .is_none_or(|other| augment(other, slots, owners, seen))
                {
                    owners.insert(candidate, index);
                    true
                } else {
                    false
                }
            })
    }

    let mut owners = BTreeMap::new();
    for (index, slot) in slots.iter().enumerate() {
        for _ in 0..slot.min {
            if !augment(index, slots, &mut owners, &mut BTreeSet::new()) {
                return None;
            }
        }
    }
    for (index, slot) in slots.iter().enumerate() {
        for _ in slot.min..slot.max {
            if owners.len() >= desired as usize
                || !augment(index, slots, &mut owners, &mut BTreeSet::new())
            {
                break;
            }
        }
    }
    if owners.len() < minimum as usize {
        return None;
    }
    let mut picks = vec![vec![]; slots.len()];
    for (object, slot) in owners {
        picks[slot].push(object);
    }
    Some(picks)
}

pub fn payment_choice_minimum(rules: &[JointRule]) -> u32 {
    rules
        .iter()
        .find_map(|rule| match rule {
            JointRule::Total { min, .. } => Some(*min),
            _ => None,
        })
        .unwrap_or_default()
}

fn before_taps(cost: &ManaCost, tapped: &[TapPick]) -> Result<ManaCost, String> {
    let mut due = cost.clone();
    for pick in tapped {
        match pick.symbol.ok_or("unassigned staged tap")? {
            TapSymbol::Color(c) => due.colored.push(c),
            TapSymbol::Generic => due.generic.add(&1.into()),
        }
    }
    Ok(due)
}

// Without a pool every payer must fit. With a pool, taps must cover each
// colour's shortfall and enough units in total; surplus mana pays generic.
// Bound the generic slot by payer count, even for an arbitrarily large X.
fn covers(cost: &ManaCost, payers: &[&TapPayer], pool: Option<&BTreeMap<Color, Quantity>>) -> bool {
    let count = payers.len() as u32;
    let minimum = if let Some(pool) = pool {
        let mut missing = cost.generic.clone();
        missing.add(&(cost.colored.len() as i64).into());
        for n in pool.values() {
            missing.subtract(n);
        }
        if missing > i64::from(count).into() {
            return false;
        }
        missing.to_u32().unwrap_or(0)
    } else {
        count
    };
    let slot = |symbol, min, max| Slot {
        role: SlotRole::Choice,
        subject: None,
        repeat: false,
        min,
        max,
        allowed: payers
            .iter()
            .filter(|p| p.pays.contains(&symbol))
            .map(|p| p.candidate)
            .collect(),
    };
    let mut colors = BTreeMap::new();
    for &color in &cost.colored {
        *colors.entry(color).or_insert(0u32) += 1;
    }
    let mut slots = Vec::new();
    for (color, max) in colors {
        let min = pool.map_or(0, |mana| {
            max.saturating_sub(
                mana.get(&color)
                    .map_or(0, |n| n.to_u32().unwrap_or(u32::MAX)),
            )
        });
        slots.push(slot(TapSymbol::Color(color), min, max));
    }
    let generic = cost.generic.to_u32().unwrap_or(count).min(count);
    if generic > 0 {
        slots.push(slot(TapSymbol::Generic, 0, generic));
    }
    distinct_payment_choices(&slots, minimum, minimum).is_some()
}

impl TapPayer {
    /// Retain precisely the edges compatible with the staged set, reopening
    /// every staged symbol. A staged payer replaces its own edge.
    pub fn retain_payable(
        payers: &mut [Self],
        cost: &ManaCost,
        tapped: &[TapPick],
    ) -> Result<(), String> {
        let full = before_taps(cost, tapped)?;
        let staged = tapped
            .iter()
            .map(|pick| {
                payers
                    .iter()
                    .find(|p| p.candidate == pick.candidate)
                    .cloned()
                    .ok_or("missing staged tap payer")
            })
            .collect::<Result<Vec<_>, _>>()?;
        for payer in payers {
            let others: Vec<_> = staged
                .iter()
                .filter(|p| p.candidate != payer.candidate)
                .collect();
            payer.pays.retain(|symbol| {
                let mut due = full.clone();
                symbol.deduct(&mut due).is_ok()
                    && (others.is_empty() || covers(&due, &others, None))
            });
        }
        Ok(())
    }
}

impl Shape {
    /// CR 702.51a, 702.126a. Fix explicit taps first, then prefer a complete
    /// payment and break ties in answer order by each payer's listed symbols.
    pub fn assign_taps(&self, picks: &[TapPick]) -> Result<Vec<TapSymbol>, String> {
        let Self::Pay {
            cost,
            pool,
            step: PayStep::Produce {
                tap_payers, tapped, ..
            },
        } = self
        else {
            return Err("tap payment not offered".into());
        };
        if tap_payers.is_empty() {
            return Err("tap payment not offered".into());
        }
        let mut due = before_taps(cost, tapped)?;
        let mut available: BTreeMap<_, _> = tap_payers.iter().map(|p| (p.candidate, p)).collect();
        let mut open = vec![];
        for pick in picks {
            let payer = available
                .remove(&pick.candidate)
                .ok_or("tap payer unavailable or duplicated")?;
            if let Some(symbol) = pick.symbol {
                if !payer.pays.contains(&symbol) {
                    return Err("tap payment symbol not offered".into());
                }
                symbol.deduct(&mut due)?;
            } else {
                open.push(payer);
            }
        }
        let mana = pool.available();
        let mandatory = open.len();
        open.extend(available.into_values());
        // A matching covering mandatory payers can be extended to cover the
        // required symbols by alternating paths without dropping those payers.
        let complete = mandatory > 0 && covers(&due, &open, Some(&mana));
        let mut next = 0;
        picks
            .iter()
            .map(|pick| {
                if let Some(symbol) = pick.symbol {
                    return Ok(symbol);
                }
                let payer = open[next];
                next += 1;
                for &symbol in &payer.pays {
                    let mut rest = due.clone();
                    if symbol.deduct(&mut rest).is_ok()
                        && covers(&rest, &open[next..mandatory], None)
                        && (!complete || covers(&rest, &open[next..], Some(&mana)))
                    {
                        due = rest;
                        return Ok(symbol);
                    }
                }
                Err("no matching tap payment".into())
            })
            .collect()
    }
}
